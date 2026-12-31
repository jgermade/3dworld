// The OpenCASCADE side of the seam.
//
// Everything OCCT-shaped is confined to this file: its exceptions are caught
// here and become error codes, its cylinder's base-at-origin convention is
// corrected here, its per-face triangulations are stitched here. Nothing
// leaves through w3d_occt.h that OCCT would recognise as its own.
//
// SPDX-License-Identifier: GPL-3.0-or-later

#include "w3d_occt.h"

#include <BRepGProp.hxx>
#include <GProp_GProps.hxx>
#include <algorithm>
#include <cmath>
#include <cstring>
#include <mutex>
#include <sstream>
#include <string>
#include <unordered_map>
#include <array>
#include <limits>
#include <map>
#include <vector>

#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_GTransform.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepLib.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <TColStd_Array1OfInteger.hxx>
#include <TColStd_Array1OfReal.hxx>
#include <TColgp_Array2OfPnt.hxx>
#include <TColStd_HArray1OfReal.hxx>
#include <TColgp_HArray1OfPnt.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepOffsetAPI_MakePipe.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <gp_Circ.hxx>
#include <gp_Pln.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <BRepPrimAPI_MakeSphere.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <Poly_Triangulation.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <Standard_Failure.hxx>

// STEP, and the machinery for keeping it quiet. See the block above
// w3d_occt_export_step.
#include <APIHeaderSection_MakeHeader.hxx>
#include <Interface_Static.hxx>
#include <Message.hxx>
#include <Message_Messenger.hxx>
#include <Message_Printer.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <StepAP214.hxx>
#include <StepAP214_Protocol.hxx>
#include <StepData_StepModel.hxx>
#include <StepData_StepWriter.hxx>
#include <TCollection_AsciiString.hxx>
#include <TCollection_HAsciiString.hxx>
#include <TDF_Label.hxx>
#include <TDF_LabelSequence.hxx>
#include <TDataStd_Name.hxx>
#include <TDocStd_Document.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>

#include <TopAbs_Orientation.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Shape.hxx>
#include <gp_Ax2.hxx>
#include <gp_GTrsf.hxx>
#include <gp_Pnt.hxx>
#include <gp_Trsf.hxx>

// Ids are never reused within a context. Same rule as the document's arena and
// for the same reason: a handle that outlives its body must stay an error
// rather than quietly name the next occupant.
// What a solid encloses, near enough to tell a part from a splinter of it.
static double enclosed(const TopoDS_Shape &shape) {
  GProp_GProps props;
  BRepGProp::VolumeProperties(shape, props, 1.0e-4);
  return props.Mass();
}

struct W3dOcctContext {
  std::unordered_map<uint32_t, TopoDS_Shape> bodies;
  uint32_t next_id = 0;

  uint32_t store(const TopoDS_Shape &shape) {
    const uint32_t id = next_id++;
    bodies.emplace(id, shape);
    return id;
  }

  // What each body encloses, for a body is never changed and working it out is
  // slow for one with many faces.
  std::unordered_map<uint32_t, double> volumes;
  double volume(uint32_t id) {
    const auto known = volumes.find(id);
    if (known != volumes.end()) {
      return known->second;
    }
    const TopoDS_Shape *shape = find(id);
    return volumes[id] = shape ? enclosed(*shape) : 0.0;
  }

  const TopoDS_Shape *find(uint32_t id) const {
    auto it = bodies.find(id);
    return it == bodies.end() ? nullptr : &it->second;
  }
};

namespace {

// Per-thread, not per-context: a message is read immediately by whoever made
// the failing call, and keeping it off the context means the reading entry
// points do not write through a shared pointer.
thread_local std::string g_last_error;

int32_t fail(const char *what) {
  g_last_error = what;
  return W3D_OCCT_ERR_FAILED;
}

int32_t fail(const Standard_Failure &e) {
  g_last_error = e.GetMessageString() ? e.GetMessageString() : "OCCT failure";
  return W3D_OCCT_ERR_FAILED;
}

// Every entry point is wrapped: an OCCT exception crossing into Rust would be
// undefined behaviour, and OCCT throws for input it dislikes rather than
// returning.
template <typename F> int32_t guarded(F &&f) {
  try {
    return f();
  } catch (const Standard_Failure &e) {
    return fail(e);
  } catch (const std::exception &e) {
    return fail(e.what());
  } catch (...) {
    return fail("unknown C++ exception");
  }
}

} // namespace

extern "C" {

W3dOcctContext *w3d_occt_context_new(void) { return new W3dOcctContext(); }

void w3d_occt_context_free(W3dOcctContext *ctx) { delete ctx; }

int32_t w3d_occt_make_box(W3dOcctContext *ctx, double sx, double sy, double sz,
                          uint32_t *out) {
  if (!(sx > 0.0) || !(sy > 0.0) || !(sz > 0.0)) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  return guarded([&] {
    // OCCT builds from a corner; the contract says origin-centred.
    const gp_Pnt corner(-sx / 2.0, -sy / 2.0, -sz / 2.0);
    *out = ctx->store(BRepPrimAPI_MakeBox(corner, sx, sy, sz).Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_make_sphere(W3dOcctContext *ctx, double radius, uint32_t *out) {
  if (!(radius > 0.0)) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  return guarded([&] {
    *out = ctx->store(BRepPrimAPI_MakeSphere(radius).Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_make_cylinder(W3dOcctContext *ctx, double radius, double height,
                               uint32_t *out) {
  if (!(radius > 0.0) || !(height > 0.0)) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  return guarded([&] {
    // OCCT's cylinder sits on its base. Ours is centred, so the axis starts
    // half a height below the origin.
    const gp_Ax2 axis(gp_Pnt(0.0, 0.0, -height / 2.0), gp_Dir(0.0, 0.0, 1.0));
    *out = ctx->store(BRepPrimAPI_MakeCylinder(axis, radius, height).Shape());
    return W3D_OCCT_OK;
  });
}

// Whether a boolean can have come out at this volume. An operation that loses
// a face says it is done and gives back a splinter, or a solid inside out.
static bool can_be(int32_t op, double a, double b, double got) {
  const double slack = 0.0005 * std::max(a, b);
  switch (op) {
  case W3D_OCCT_OP_UNION:
    return got >= std::max(a, b) - slack && got <= a + b + slack;
  case W3D_OCCT_OP_DIFFERENCE:
    return got >= std::max(a - b, 0.0) - slack && got <= a + slack;
  default:
    return got >= -slack && got <= std::min(a, b) + slack;
  }
}

// One try at it, and whether what came out can be right.
static int32_t combined(int32_t op, const TopoDS_Shape &a, const TopoDS_Shape &b,
                        double va, double vb, double fuzzy, TopoDS_Shape &made,
                        double &got) {
  BRepAlgoAPI_Fuse fuse;
  BRepAlgoAPI_Cut cut;
  BRepAlgoAPI_Common common;
  const auto done = [&](BRepAlgoAPI_BooleanOperation &algo) {
    TopTools_ListOfShape args, tools;
    args.Append(a);
    tools.Append(b);
    algo.SetArguments(args);
    algo.SetTools(tools);
    if (fuzzy > 0.0) {
      algo.SetFuzzyValue(fuzzy);
    }
    algo.SetRunParallel(Standard_True);
    algo.Build();
    return algo.IsDone();
  };
  BRepAlgoAPI_BooleanOperation *algo = nullptr;
  switch (op) {
  case W3D_OCCT_OP_UNION:
    algo = &fuse;
    break;
  case W3D_OCCT_OP_DIFFERENCE:
    algo = &cut;
    break;
  case W3D_OCCT_OP_INTERSECTION:
    algo = &common;
    break;
  default:
    return W3D_OCCT_ERR_UNSUPPORTED;
  }
  if (!done(*algo)) {
    return fail("boolean did not complete");
  }
  made = algo->Shape();
  got = enclosed(made);
  // A sheet or a solid already inside out has no volume to hold it to.
  if (!(va > 0.0 && vb > 0.0)) {
    return W3D_OCCT_OK;
  }
  if (!can_be(op, va, vb, got)) {
    return fail("the boolean lost part of a solid");
  }
  // It can also give back what it was given. That is right only for a solid
  // that has nothing in common with the first, or, to add, that is all in it.
  if (op != W3D_OCCT_OP_INTERSECTION && std::abs(got - va) < 0.02 * vb && done(common)) {
    const double both = enclosed(common.Shape());
    const double missed = op == W3D_OCCT_OP_UNION ? vb - both : both;
    if (missed > 0.05 * vb) {
      return fail("the boolean did nothing");
    }
  }
  return W3D_OCCT_OK;
}

int32_t w3d_occt_boolean(W3dOcctContext *ctx, int32_t op, uint32_t a, uint32_t b,
                         double fuzzy, uint32_t *out) {
  const TopoDS_Shape *sa = ctx->find(a);
  const TopoDS_Shape *sb = ctx->find(b);
  if (!sa || !sb) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    // Copies, because `store` may rehash the map and invalidate sa/sb, and
    // because the contract requires the operands to survive untouched.
    const TopoDS_Shape shape_a = *sa;
    const TopoDS_Shape shape_b = *sb;

    const double va = ctx->volume(a), vb = ctx->volume(b);
    // Where two skins all but touch, an operation that is asked to be exact can
    // lose a face, and one that takes them for the same does not. Looser only
    // when it has gone wrong, and never by more than anybody could make.
    TopoDS_Shape made;
    int32_t how = W3D_OCCT_OK;
    for (const double loose : {fuzzy, 1.0e-4, 1.0e-3}) {
      if (loose < fuzzy) {
        continue;
      }
      double got = 0.0;
      how = combined(op, shape_a, shape_b, va, vb, loose, made, got);
      if (how == W3D_OCCT_OK) {
        *out = ctx->store(made);
        ctx->volumes[*out] = got;
        return how;
      }
    }
    return how;
  });
}

static bool is_rigid_plus_uniform_scale(const double *m) {
  // m is 12 doubles: m[0..3] is row 0, m[4..7] is row 1, m[8..11] is row 2
  double c0[3] = {m[0], m[4], m[8]};
  double c1[3] = {m[1], m[5], m[9]};
  double c2[3] = {m[2], m[6], m[10]};

  double l0_sq = c0[0] * c0[0] + c0[1] * c0[1] + c0[2] * c0[2];
  double l1_sq = c1[0] * c1[0] + c1[1] * c1[1] + c1[2] * c1[2];
  double l2_sq = c2[0] * c2[0] + c2[1] * c2[1] + c2[2] * c2[2];

  constexpr double tol = 1e-5;
  if (std::abs(l0_sq - l1_sq) > tol || std::abs(l1_sq - l2_sq) > tol) {
    return false;
  }
  double dot01 = c0[0] * c1[0] + c0[1] * c1[1] + c0[2] * c1[2];
  double dot12 = c1[0] * c2[0] + c1[1] * c2[1] + c1[2] * c2[2];
  double dot20 = c2[0] * c0[0] + c2[1] * c0[1] + c2[2] * c0[2];

  return std::abs(dot01) <= tol && std::abs(dot12) <= tol && std::abs(dot20) <= tol;
}

int32_t w3d_occt_transform(W3dOcctContext *ctx, uint32_t body, const double *m34,
                           uint32_t *out) {
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    const TopoDS_Shape shape = *s;
    // gp_Trsf is rigid-plus-uniform-scale and silently normalises non-uniform
    // scales without throwing. Detect rigid-plus-uniform scale explicitly first;
    // fall back to gp_GTrsf for non-uniform scaling or shear.
    if (is_rigid_plus_uniform_scale(m34)) {
      try {
        gp_Trsf t;
        t.SetValues(m34[0], m34[1], m34[2], m34[3], m34[4], m34[5], m34[6],
                    m34[7], m34[8], m34[9], m34[10], m34[11]);
        *out = ctx->store(BRepBuilderAPI_Transform(shape, t, Standard_True).Shape());
        return W3D_OCCT_OK;
      } catch (const Standard_Failure &) {
        // Fall through to GTransform if gp_Trsf rejected construction
      }
    }
    gp_GTrsf g;
    for (int row = 0; row < 3; ++row) {
      for (int col = 0; col < 4; ++col) {
        g.SetValue(row + 1, col + 1, m34[row * 4 + col]);
      }
    }
    *out = ctx->store(BRepBuilderAPI_GTransform(shape, g, Standard_True).Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_copy(W3dOcctContext *ctx, uint32_t body, uint32_t *out) {
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  // A shallow TopoDS_Shape copy shares the underlying TShape by reference
  // count, so it outlives the original's deletion. That is enough *because
  // bodies are immutable*: sharing is unobservable when nothing mutates. A
  // BRepBuilderAPI_Copy would be a deep copy nobody can tell apart, paid for.
  const TopoDS_Shape shape = *s;
  *out = ctx->store(shape);
  return W3D_OCCT_OK;
}

int32_t w3d_occt_delete(W3dOcctContext *ctx, uint32_t body) {
  ctx->volumes.erase(body);
  return ctx->bodies.erase(body) == 1 ? W3D_OCCT_OK : W3D_OCCT_ERR_UNKNOWN_BODY;
}

int32_t w3d_occt_fillet(W3dOcctContext *ctx, uint32_t body, double radius, uint32_t *out) {
  if (radius <= 0.0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    BRepFilletAPI_MakeFillet maker(*s);
    uint32_t edge_count = 0;
    for (TopExp_Explorer e(*s, TopAbs_EDGE); e.More(); e.Next()) {
      maker.Add(radius, TopoDS::Edge(e.Current()));
      edge_count++;
    }
    if (edge_count == 0) {
      return fail("the body has no edges to fillet");
    }
    maker.Build();
    if (!maker.IsDone()) {
      return fail("fillet operation failed: OpenCASCADE could not construct blend surfaces");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_chamfer(W3dOcctContext *ctx, uint32_t body, double distance, uint32_t *out) {
  if (distance <= 0.0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    BRepFilletAPI_MakeChamfer maker(*s);
    uint32_t edge_count = 0;
    for (TopExp_Explorer e(*s, TopAbs_EDGE); e.More(); e.Next()) {
      maker.Add(distance, TopoDS::Edge(e.Current()));
      edge_count++;
    }
    if (edge_count == 0) {
      return fail("the body has no edges to chamfer");
    }
    maker.Build();
    if (!maker.IsDone()) {
      return fail("chamfer operation failed: OpenCASCADE could not construct bevel surfaces");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

namespace {

/* The edges a per-edge blend was asked for, resolved against the shape's own
 * edge map — the numbering `w3d_occt_tessellate` reports in `edge_of_line`.
 *
 * Deduplicated, because a caller that mapped picked wireframe segments to edges
 * will name one edge once per segment, and `BRepFilletAPI::Add` on an edge it
 * already holds is not something to find out about from OCCT. Sorted so that the
 * blend is built in the shape's edge order rather than the order the user
 * happened to click, which keeps the same selection giving the same solid. */
int32_t resolve_edges(const TopoDS_Shape &shape, const uint32_t *edges, uint32_t edge_count,
                      std::vector<TopoDS_Edge> &out) {
  if (edge_count == 0 || edges == nullptr) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  TopTools_IndexedMapOfShape edge_map;
  TopExp::MapShapes(shape, TopAbs_EDGE, edge_map);
  const uint32_t extent = static_cast<uint32_t>(edge_map.Extent());
  std::vector<uint32_t> wanted(edges, edges + edge_count);
  std::sort(wanted.begin(), wanted.end());
  wanted.erase(std::unique(wanted.begin(), wanted.end()), wanted.end());
  for (uint32_t id : wanted) {
    if (id >= extent) {
      return W3D_OCCT_ERR_DEGENERATE;
    }
    out.push_back(TopoDS::Edge(edge_map(static_cast<int>(id) + 1)));
  }
  return W3D_OCCT_OK;
}

} // namespace

int32_t w3d_occt_fillet_edges(W3dOcctContext *ctx, uint32_t body, const uint32_t *edges,
                              uint32_t edge_count, double radius, uint32_t *out) {
  if (radius <= 0.0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    std::vector<TopoDS_Edge> chosen;
    const int32_t resolved = resolve_edges(*s, edges, edge_count, chosen);
    if (resolved != W3D_OCCT_OK) {
      return resolved;
    }
    BRepFilletAPI_MakeFillet maker(*s);
    for (const TopoDS_Edge &edge : chosen) {
      maker.Add(radius, edge);
    }
    maker.Build();
    if (!maker.IsDone()) {
      return fail("fillet operation failed: OpenCASCADE could not construct blend surfaces "
                  "for the edges named");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_chamfer_edges(W3dOcctContext *ctx, uint32_t body, const uint32_t *edges,
                               uint32_t edge_count, double distance, uint32_t *out) {
  if (distance <= 0.0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    std::vector<TopoDS_Edge> chosen;
    const int32_t resolved = resolve_edges(*s, edges, edge_count, chosen);
    if (resolved != W3D_OCCT_OK) {
      return resolved;
    }
    BRepFilletAPI_MakeChamfer maker(*s);
    for (const TopoDS_Edge &edge : chosen) {
      maker.Add(distance, edge);
    }
    maker.Build();
    if (!maker.IsDone()) {
      return fail("chamfer operation failed: OpenCASCADE could not construct bevel surfaces "
                  "for the edges named");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_shell(W3dOcctContext *ctx, uint32_t body, uint32_t face_id, double thickness, uint32_t *out) {
  if (thickness <= 0.0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    TopTools_ListOfShape closing_faces;
    uint32_t current_face = 0;
    for (TopExp_Explorer e(*s, TopAbs_FACE); e.More(); e.Next()) {
      if (current_face == face_id) {
        closing_faces.Append(e.Current());
      }
      current_face++;
    }
    BRepOffsetAPI_MakeThickSolid maker;
    maker.MakeThickSolidByJoin(*s, closing_faces, -thickness, 1e-3);
    if (!maker.IsDone()) {
      return fail("shell operation failed: OpenCASCADE could not construct hollow solid");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

namespace {

/// The plane a profile is drawn on, as OpenCASCADE's own axis placement.
gp_Ax2 profile_plane(const W3dOcctProfile &p) {
  const gp_Pnt origin(p.origin[0], p.origin[1], p.origin[2]);
  const gp_Dir x(p.x_axis[0], p.x_axis[1], p.x_axis[2]);
  const gp_Dir y(p.y_axis[0], p.y_axis[1], p.y_axis[2]);
  return gp_Ax2(origin, x.Crossed(y), x);
}

gp_Pnt profile_point(const W3dOcctProfile &p, double u, double v) {
  return gp_Pnt(p.origin[0] + p.x_axis[0] * u + p.y_axis[0] * v,
                p.origin[1] + p.x_axis[1] * u + p.y_axis[1] * v,
                p.origin[2] + p.x_axis[2] * u + p.y_axis[2] * v);
}

/// The closed curve through a smooth profile's points.
Handle(Geom_BSplineCurve) smooth_curve(const W3dOcctProfile &p) {
  Handle(TColgp_HArray1OfPnt) points =
      new TColgp_HArray1OfPnt(1, static_cast<Standard_Integer>(p.vertex_count));
  for (uint32_t i = 0; i < p.vertex_count; ++i) {
    points->SetValue(static_cast<Standard_Integer>(i + 1),
                     profile_point(p, p.vertices[i * 2], p.vertices[i * 2 + 1]));
  }
  // The same parameters whatever the shape. Left to itself this spaces them
  // by the distances between the points, so every section of a loft had knots
  // of its own, the surface had the knots of all of them, and thirteen
  // sections took longer to join than anybody waits.
  Handle(TColStd_HArray1OfReal) parameters =
      new TColStd_HArray1OfReal(1, static_cast<Standard_Integer>(p.vertex_count) + 1);
  for (Standard_Integer i = parameters->Lower(); i <= parameters->Upper(); ++i) {
    parameters->SetValue(i, static_cast<Standard_Real>(i - 1));
  }
  GeomAPI_Interpolate through(points, parameters, Standard_True /* periodic */,
                              Precision::Confusion());
  through.Perform();
  if (!through.IsDone()) {
    throw Standard_Failure("no smooth curve goes through those points");
  }
  return through.Curve();
}

/// An outline's lines from each of its corners to the next. The ones with
/// nothing between their corners are straight.
std::vector<Handle(Geom_BSplineCurve)> stretches(const W3dOcctProfile &p) {
  const uint32_t n = p.vertex_count;
  const auto point = [&](uint32_t i) {
    return profile_point(p, p.vertices[i % n * 3], p.vertices[i % n * 3 + 1]);
  };
  const auto corner = [&](uint32_t i) { return p.vertices[i % n * 3 + 2] == 0.0; };
  uint32_t from = 0;
  while (from < n && !corner(from)) {
    ++from;
  }
  if (from == n) {
    throw Standard_Failure("an outline without a corner");
  }
  std::vector<Handle(Geom_BSplineCurve)> all;
  for (uint32_t i = from; i < from + n;) {
    uint32_t to = i + 1;
    while (!corner(to)) {
      ++to;
    }
    const auto count = static_cast<Standard_Integer>(to - i) + 1;
    Handle(TColgp_HArray1OfPnt) points = new TColgp_HArray1OfPnt(1, count);
    Handle(TColStd_HArray1OfReal) at = new TColStd_HArray1OfReal(1, count);
    for (Standard_Integer k = 1; k <= count; ++k) {
      points->SetValue(k, point(i + static_cast<uint32_t>(k) - 1));
      // As far along as it says, and at the next corner all of the way.
      const uint32_t v = (i + static_cast<uint32_t>(k) - 1) % n;
      at->SetValue(k, k == count ? 1.0 : p.vertices[v * 3 + 2]);
    }
    if (count == 2) {
      TColgp_Array1OfPnt poles(1, 2);
      poles.SetValue(1, points->Value(1));
      poles.SetValue(2, points->Value(2));
      TColStd_Array1OfReal knots(1, 2);
      knots.SetValue(1, 0.0);
      knots.SetValue(2, 1.0);
      TColStd_Array1OfInteger mults(1, 2);
      mults.Init(2);
      all.push_back(new Geom_BSplineCurve(poles, knots, mults, 1));
    } else {
      // Each point's slope from the ones beside it and nothing further, for one
      // that has to be as smooth as it can swings where some are near and
      // others are far.
      const auto h = [&](Standard_Integer k) { return at->Value(k + 1) - at->Value(k); };
      const auto to = [&](Standard_Integer k) {
        return gp_Vec(points->Value(k), points->Value(k + 1)) / h(k);
      };
      const auto slope = [&](Standard_Integer k) {
        if (k == 1) {
          return to(1) + (to(1) - to(2)) * (h(1) / (h(1) + h(2)));
        }
        if (k == count) {
          return to(k - 1) + (to(k - 1) - to(k - 2)) * (h(k - 1) / (h(k - 1) + h(k - 2)));
        }
        return to(k - 1) + (to(k) - to(k - 1)) * (h(k - 1) / (h(k - 1) + h(k)));
      };
      TColgp_Array1OfPnt poles(1, 2 * count);
      TColStd_Array1OfReal knots(1, count);
      TColStd_Array1OfInteger mults(1, count);
      for (Standard_Integer k = 1; k <= count; ++k) {
        const gp_Pnt &p = points->Value(k);
        const gp_Vec s = slope(k);
        poles.SetValue(2 * k - 1, k == 1 ? p : p.Translated(s * (-h(k - 1) / 3.0)));
        poles.SetValue(2 * k, k == count ? p : p.Translated(s * (h(k) / 3.0)));
        knots.SetValue(k, at->Value(k));
        mults.SetValue(k, k == 1 || k == count ? 4 : 2);
      }
      all.push_back(new Geom_BSplineCurve(poles, knots, mults, 3));
    }
    i = to;
  }
  return all;
}

/// The closed outline a profile describes, in three dimensions.
///
/// A rectangle and a circle are centred on the plane's origin, as the contract
/// says a profile is; a polygon's vertices say where it is. The caller has
/// already refused a profile that is not a region — fewer than three corners, no
/// area, an outline that crosses itself — in `Profile::validate`, on the Rust
/// side, so that both backends refuse the same sketches for the same reasons.
TopoDS_Wire profile_wire(const W3dOcctProfile &p) {
  if (p.kind == 1) { // a disc
    const gp_Circ circle(profile_plane(p), p.p1);
    return BRepBuilderAPI_MakeWire(BRepBuilderAPI_MakeEdge(circle).Edge()).Wire();
  }
  if (p.kind == 3 && p.vertices && p.vertex_count >= 3) { // one closed curve
    return BRepBuilderAPI_MakeWire(BRepBuilderAPI_MakeEdge(smooth_curve(p)).Edge()).Wire();
  }
  if (p.kind == 4 && p.vertices && p.vertex_count >= 3) { // with corners
    BRepBuilderAPI_MakeWire wire;
    for (const auto &curve : stretches(p)) {
      wire.Add(BRepBuilderAPI_MakeEdge(curve).Edge());
    }
    return wire.Wire();
  }
  BRepBuilderAPI_MakePolygon poly;
  if (p.kind == 2 && p.vertices && p.vertex_count >= 3) {
    for (uint32_t i = 0; i < p.vertex_count; ++i) {
      poly.Add(profile_point(p, p.vertices[i * 2], p.vertices[i * 2 + 1]));
    }
  } else { // a rectangle, centred
    const double w = p.p1 / 2.0;
    const double h = (p.p2 > 0.0 ? p.p2 : p.p1) / 2.0;
    poly.Add(profile_point(p, -w, -h));
    poly.Add(profile_point(p, w, -h));
    poly.Add(profile_point(p, w, h));
    poly.Add(profile_point(p, -w, h));
  }
  poly.Close();
  return poly.Wire();
}

/// The planar face that outline bounds — what every one of these operations
/// sweeps.
TopoDS_Face profile_face(const W3dOcctProfile &p) {
  const TopoDS_Wire wire = profile_wire(p);
  return BRepBuilderAPI_MakeFace(gp_Pln(profile_plane(p)), wire, Standard_True).Face();
}

/// Whether every section is drawn with the same number of points, so that each
/// point has its own partner in the next one up. Two are a straight matter, and
/// `ThruSections` has no trouble with it.
bool can_be_skinned(const W3dOcctProfile *profiles, uint32_t count) {
  if (count < 3) {
    return false;
  }
  for (uint32_t i = 0; i < count; ++i) {
    const W3dOcctProfile &p = profiles[i];
    if ((p.kind < 2 || p.kind > 4) || !p.vertices || p.vertex_count < 3 ||
        p.kind != profiles[0].kind || p.vertex_count != profiles[0].vertex_count) {
      return false;
    }
    for (uint32_t k = 0; p.kind == 4 && k < p.vertex_count; ++k) {
      if (p.vertices[k * 3 + 2] != profiles[0].vertices[k * 3 + 2]) {
        return false;
      }
    }
  }
  return true;
}

/// The slope a curve takes at each of `at`, so that between two of `values` it
/// never leaves the range they set (Fritsch and Carlson, 1980).
std::vector<double> gentle_slopes(const std::vector<double> &at, const std::vector<double> &values) {
  const size_t n = at.size();
  if (n == 2) {
    const double slope = (values[1] - values[0]) / (at[1] - at[0]);
    return {slope, slope};
  }
  const auto step = [&](size_t i) { return at[i + 1] - at[i]; };
  const auto rise = [&](size_t i) { return (values[i + 1] - values[i]) / step(i); };
  std::vector<double> slopes(n, 0.0);
  for (size_t i = 1; i + 1 < n; ++i) {
    const double before = rise(i - 1), after = rise(i);
    if (before * after > 0.0) {
      const double a = 2.0 * step(i) + step(i - 1), b = step(i) + 2.0 * step(i - 1);
      slopes[i] = (a + b) / (a / before + b / after);
    }
  }
  const auto end = [](double near, double far, double h, double further) {
    const double slope = ((2.0 * h + further) * near - h * far) / (h + further);
    if (slope * near <= 0.0) {
      return 0.0;
    }
    return near * far <= 0.0 && std::abs(slope) > 3.0 * std::abs(near) ? 3.0 * near : slope;
  };
  slopes[0] = end(rise(0), rise(1), step(0), step(1));
  slopes[n - 1] = end(rise(n - 2), rise(n - 3), step(n - 2), step(n - 3));
  return slopes;
}

/// The sides of a solid, which pass through every section and swing outside
/// none.
///
/// `ThruSections` approximates its sides. Sections are not evenly far apart — a
/// rounded end is four of them in the space of one — and there it swung out to
/// twenty times the size of a limb, or never came back at all. These are the
/// same cubics worked out directly: each point goes to its partner in the next
/// section, and a limb typed as nine wide is nine wide and not nine and a bit.
void add_sides(BRepBuilderAPI_Sewing &sewing, const W3dOcctProfile *profiles, uint32_t count) {
  const bool smooth = profiles[0].kind == 3;
  const auto corners = static_cast<Standard_Integer>(profiles[0].vertex_count);
  const bool mixed = profiles[0].kind == 4;
  std::vector<Handle(Geom_BSplineCurve)> curves;
  // Of the first section, for what the others share with it.
  std::vector<Handle(Geom_BSplineCurve)> between;
  std::vector<std::vector<gp_Pnt>> rows;
  for (uint32_t i = 0; i < count; ++i) {
    std::vector<gp_Pnt> row;
    if (smooth) {
      curves.push_back(smooth_curve(profiles[i]));
      for (Standard_Integer k = 1; k <= curves.back()->NbPoles(); ++k) {
        row.push_back(curves.back()->Pole(k));
      }
    } else if (mixed) {
      const auto all = stretches(profiles[i]);
      for (const auto &curve : all) {
        for (Standard_Integer k = 1; k <= curve->NbPoles(); ++k) {
          row.push_back(curve->Pole(k));
        }
      }
      if (between.empty()) {
        between = all;
      }
    } else {
      for (Standard_Integer k = 0; k < corners; ++k) {
        row.push_back(profile_point(profiles[i], profiles[i].vertices[k * 2],
                                    profiles[i].vertices[k * 2 + 1]));
      }
    }
    rows.push_back(std::move(row));
  }
  const size_t across = rows[0].size();

  // As far along as the points have gone, on average.
  std::vector<double> at(count, 0.0);
  for (uint32_t i = 1; i < count; ++i) {
    double gone = 0.0;
    for (size_t k = 0; k < across; ++k) {
      gone += rows[i][k].Distance(rows[i - 1][k]);
    }
    at[i] = at[i - 1] + gone / static_cast<double>(across);
    if (at[i] - at[i - 1] <= Precision::Confusion()) {
      throw Standard_Failure("two of the sections are in the same place");
    }
  }

  // The cubics as poles: each section, and a third of the way along its slope
  // to either side.
  const auto up = static_cast<Standard_Integer>(2 * count);
  std::vector<std::vector<gp_Pnt>> poles(across, std::vector<gp_Pnt>(up));
  for (size_t k = 0; k < across; ++k) {
    for (int axis = 1; axis <= 3; ++axis) {
      std::vector<double> values;
      for (const auto &row : rows) {
        values.push_back(row[k].Coord(axis));
      }
      const std::vector<double> slopes = gentle_slopes(at, values);
      const size_t last = count - 1;
      poles[k][0].SetCoord(axis, values[0]);
      poles[k][up - 1].SetCoord(axis, values[last]);
      for (size_t i = 0; i < last; ++i) {
        const double third = (at[i + 1] - at[i]) / 3.0;
        poles[k][2 * i + 1].SetCoord(axis, values[i] + third * slopes[i]);
        poles[k][2 * i + 2].SetCoord(axis, values[i + 1] - third * slopes[i + 1]);
      }
    }
  }
  const auto knots = static_cast<Standard_Integer>(count);
  TColStd_Array1OfReal up_knots(1, knots);
  TColStd_Array1OfInteger up_mults(1, knots);
  for (Standard_Integer i = 1; i <= knots; ++i) {
    up_knots.SetValue(i, at[i - 1]);
    up_mults.SetValue(i, i == 1 || i == knots ? 4 : 2);
  }

  const auto side = [&](const std::vector<size_t> &columns, const TColStd_Array1OfReal &round_knots,
                        const TColStd_Array1OfInteger &round_mults, int degree, bool periodic) {
    TColgp_Array2OfPnt grid(1, static_cast<Standard_Integer>(columns.size()), 1, up);
    for (size_t c = 0; c < columns.size(); ++c) {
      for (Standard_Integer v = 0; v < up; ++v) {
        grid.SetValue(static_cast<Standard_Integer>(c + 1), v + 1, poles[columns[c]][v]);
      }
    }
    Handle(Geom_BSplineSurface) surface =
        new Geom_BSplineSurface(grid, round_knots, up_knots, round_mults, up_mults, degree, 3,
                                periodic ? Standard_True : Standard_False, Standard_False);
    BRepBuilderAPI_MakeFace face(surface, Precision::Confusion());
    if (!face.IsDone()) {
      throw Standard_Failure("a side of the sections could not be made");
    }
    sewing.Add(face.Face());
  };
  if (smooth) {
    std::vector<size_t> columns(across);
    for (size_t k = 0; k < across; ++k) {
      columns[k] = k;
    }
    TColStd_Array1OfReal round_knots(1, curves[0]->NbKnots());
    TColStd_Array1OfInteger round_mults(1, curves[0]->NbKnots());
    for (Standard_Integer i = 1; i <= curves[0]->NbKnots(); ++i) {
      round_knots.SetValue(i, curves[0]->Knot(i));
      round_mults.SetValue(i, curves[0]->Multiplicity(i));
    }
    side(columns, round_knots, round_mults, curves[0]->Degree(), true);
  } else if (mixed) {
    size_t first = 0;
    for (const auto &curve : between) {
      std::vector<size_t> columns(static_cast<size_t>(curve->NbPoles()));
      for (size_t k = 0; k < columns.size(); ++k) {
        columns[k] = first + k;
      }
      first += columns.size();
      // As long one way as it is the other, as `at` is: from nought to one along
      // forty millimetres and in millimetres up two, and what makes a mesh of it
      // joins one end to the other.
      double length = 0.0;
      for (size_t k = columns.front(); k < columns.back(); ++k) {
        length += rows[0][k].Distance(rows[0][k + 1]);
      }
      length = std::max(length, 1.0e-3);
      TColStd_Array1OfReal round_knots(1, curve->NbKnots());
      TColStd_Array1OfInteger round_mults(1, curve->NbKnots());
      for (Standard_Integer i = 1; i <= curve->NbKnots(); ++i) {
        round_knots.SetValue(i, curve->Knot(i) * length);
        round_mults.SetValue(i, curve->Multiplicity(i));
      }
      side(columns, round_knots, round_mults, curve->Degree(), false);
    }
  } else {
    TColStd_Array1OfReal round_knots(1, 2);
    round_knots.SetValue(1, 0.0);
    round_knots.SetValue(2, 1.0);
    TColStd_Array1OfInteger round_mults(1, 2);
    round_mults.Init(2);
    for (size_t k = 0; k < across; ++k) {
      side({k, (k + 1) % across}, round_knots, round_mults, 1, false);
    }
  }
}

/// What has been sewn, if there is no gap left in it.
TopoDS_Solid closed_solid(BRepBuilderAPI_Sewing &sewing) {
  sewing.Perform();
  TopExp_Explorer shells(sewing.SewedShape(), TopAbs_SHELL);
  if (!shells.More() || sewing.NbFreeEdges() != 0) {
    throw Standard_Failure("the sections do not close into a solid");
  }
  TopTools_IndexedMapOfShape all;
  TopExp::MapShapes(sewing.SewedShape(), TopAbs_SHELL, all);
  if (all.Extent() != 1) {
    throw Standard_Failure("the sections make more than one solid");
  }
  TopoDS_Solid solid = BRepBuilderAPI_MakeSolid(TopoDS::Shell(shells.Current())).Solid();
  if (!BRepLib::OrientClosedSolid(solid)) {
    throw Standard_Failure("the sections do not close into a solid");
  }
  return solid;
}

TopoDS_Shape skinned(const W3dOcctProfile *profiles, uint32_t count) {
  BRepBuilderAPI_Sewing sewing(1.0e-5);
  add_sides(sewing, profiles, count);
  sewing.Add(profile_face(profiles[0]));
  sewing.Add(profile_face(profiles[count - 1]));
  return closed_solid(sewing);
}

/// One stretch of an outline where a run ends, with the solid it is the edge of
/// on its left if that solid's own end is a face looking up.
struct CapEdge {
  Handle(Geom_BSplineCurve) curve;
  std::vector<gp_Pnt2d> line;
  bool up;
  bool gone = false;
};

double turn(const gp_Pnt2d &a, const gp_Pnt2d &b, const gp_Pnt2d &c) {
  return (b.X() - a.X()) * (c.Y() - a.Y()) - (b.Y() - a.Y()) * (c.X() - a.X());
}

/// The flat faces there are at one level: where what is below ends and nothing
/// goes on, looking up, and where something begins on nothing, looking down.
///
/// Both are worked out from the edges alone. What ends goes round with its
/// inside on the left and what begins the other way, so an edge that both have
/// is there once each way and goes; and what is left goes round what one has
/// and the other has not.
void add_steps(BRepBuilderAPI_Sewing &sewing, std::vector<CapEdge> &edges, const gp_Ax3 &frame) {
  const double same = 1.0e-7, touching = 1.0e-5;
  const auto equal = [&](const CapEdge &a, const CapEdge &b) {
    const Standard_Integer n = a.curve->NbPoles();
    if (n != b.curve->NbPoles()) {
      return false;
    }
    for (Standard_Integer i = 1; i <= n; ++i) {
      if (a.curve->Pole(i).Distance(b.curve->Pole(n + 1 - i)) > same) {
        return false;
      }
    }
    return true;
  };
  for (size_t i = 0; i < edges.size(); ++i) {
    for (size_t j = i + 1; j < edges.size() && !edges[i].gone; ++j) {
      if (!edges[j].gone && equal(edges[i], edges[j])) {
        edges[i].gone = edges[j].gone = true;
      }
    }
  }
  std::vector<CapEdge> left;
  for (const CapEdge &e : edges) {
    if (!e.gone) {
      left.push_back(e);
    }
  }
  // Which side of each has one of the faces. How many times everything goes
  // round a place just to its left says so: once, not at all, or once backwards.
  const auto times = [&](const gp_Pnt2d &p) {
    int n = 0;
    for (const CapEdge &e : left) {
      for (size_t i = 0; i + 1 < e.line.size(); ++i) {
        const gp_Pnt2d &a = e.line[i], &b = e.line[i + 1];
        if (a.Y() <= p.Y() && b.Y() > p.Y() && turn(a, b, p) > 0.0) {
          ++n;
        } else if (a.Y() > p.Y() && b.Y() <= p.Y() && turn(a, b, p) < 0.0) {
          --n;
        }
      }
    }
    return n;
  };
  for (CapEdge &e : left) {
    const size_t half = (e.line.size() - 1) / 2;
    const gp_Pnt2d &a = e.line[half], &b = e.line[half + 1];
    gp_Vec2d along(a, b);
    if (along.Magnitude() < 1.0e-12) {
      throw Standard_Failure("an edge of no length where two sections meet");
    }
    along.Normalize();
    const double off = std::min(2.0e-6, a.Distance(b) * 0.01);
    const gp_Pnt2d by((a.X() + b.X()) / 2.0 - along.Y() * off, (a.Y() + b.Y()) / 2.0 + along.X() * off);
    const int n = times(by);
    if (n != 0 && n != 1) {
      throw Standard_Failure("two sections that meet cross each other");
    }
    e.up = n == 1;
  }
  // From each edge to the next one of the same face: the first there is on the
  // side the face is.
  struct Loop {
    std::vector<size_t> edges;
    std::vector<gp_Pnt2d> line;
    double area = 0.0;
  };
  std::vector<bool> used(left.size(), false);
  const auto heading = [](const gp_Pnt2d &from, const gp_Pnt2d &to) {
    return std::atan2(to.Y() - from.Y(), to.X() - from.X());
  };
  std::vector<Loop> loops[2];
  for (size_t start = 0; start < left.size(); ++start) {
    if (used[start]) {
      continue;
    }
    Loop loop;
    const bool up = left[start].up;
    size_t now = start;
    do {
      used[now] = true;
      loop.edges.push_back(now);
      const auto &line = left[now].line;
      loop.line.insert(loop.line.end(), line.begin(), line.end() - 1);
      const gp_Pnt2d &end = line.back();
      const double back = heading(end, line[line.size() - 2]);
      size_t next = left.size();
      double least = 10.0;
      for (size_t i = 0; i < left.size(); ++i) {
        if (left[i].up != up || (used[i] && i != start) ||
            left[i].line.front().Distance(end) > touching) {
          continue;
        }
        const double way = heading(left[i].line[0], left[i].line[1]);
        double round = std::fmod(up ? back - way : way - back, 2.0 * M_PI);
        if (round <= 1.0e-9) {
          round += 2.0 * M_PI;
        }
        if (round < least) {
          least = round;
          next = i;
        }
      }
      if (next == left.size()) {
        throw Standard_Failure("a step between two sections does not close");
      }
      now = next;
    } while (now != start);
    for (size_t i = 0; i < loop.line.size(); ++i) {
      const gp_Pnt2d &a = loop.line[i], &b = loop.line[(i + 1) % loop.line.size()];
      loop.area += (a.X() * b.Y() - a.Y() * b.X()) / 2.0;
    }
    loops[up ? 1 : 0].push_back(std::move(loop));
  }
  const auto holds = [](const Loop &loop, const gp_Pnt2d &p) {
    bool in = false;
    for (size_t i = 0; i < loop.line.size(); ++i) {
      const gp_Pnt2d &a = loop.line[i], &b = loop.line[(i + 1) % loop.line.size()];
      if ((a.Y() > p.Y()) != (b.Y() > p.Y()) &&
          p.X() < a.X() + (b.X() - a.X()) * (p.Y() - a.Y()) / (b.Y() - a.Y())) {
        in = !in;
      }
    }
    return in;
  };
  const auto wire = [&](const Loop &loop) {
    BRepBuilderAPI_MakeWire made;
    for (const size_t i : loop.edges) {
      made.Add(BRepBuilderAPI_MakeEdge(left[i].curve).Edge());
    }
    if (!made.IsDone()) {
      throw Standard_Failure("the edge of a step does not close");
    }
    return made.Wire();
  };
  for (const bool up : {true, false}) {
    const auto &all = loops[up ? 1 : 0];
    gp_Ax3 plane = frame;
    if (!up) {
      plane.ZReverse();
      plane.YReverse();
    }
    std::vector<size_t> outer;
    for (size_t i = 0; i < all.size(); ++i) {
      if ((all[i].area > 0.0) == up) {
        outer.push_back(i);
      }
    }
    std::vector<std::vector<size_t>> inside(all.size());
    for (size_t i = 0; i < all.size(); ++i) {
      if ((all[i].area > 0.0) == up) {
        continue;
      }
      size_t in = all.size();
      for (const size_t o : outer) {
        if (holds(all[o], all[i].line[0]) &&
            (in == all.size() || std::abs(all[o].area) < std::abs(all[in].area))) {
          in = o;
        }
      }
      if (in == all.size()) {
        throw Standard_Failure("a hole in a step with nothing round it");
      }
      inside[in].push_back(i);
    }
    for (const size_t o : outer) {
      BRepBuilderAPI_MakeFace face(gp_Pln(plane), wire(all[o]), Standard_True);
      for (const size_t i : inside[o]) {
        face.Add(wire(all[i]));
      }
      if (!face.IsDone()) {
        throw Standard_Failure("a step could not be made");
      }
      sewing.Add(face.Face());
    }
  }
}

/// Runs of sections one on top of another, as one solid.
TopoDS_Shape stacked(const W3dOcctProfile *profiles, const uint32_t *counts, uint32_t run_count) {
  // What is the same is the very same, and there may be an edge of two
  // thousandths next to it.
  BRepBuilderAPI_Sewing sewing(1.0e-6);
  const gp_Ax3 frame(profile_plane(profiles[0]));
  const auto flat = [&](const gp_Pnt &p) {
    const gp_Vec v(frame.Location(), p);
    return gp_Pnt2d(v.Dot(gp_Vec(frame.XDirection())), v.Dot(gp_Vec(frame.YDirection())));
  };
  struct Step {
    double height;
    std::vector<CapEdge> edges;
  };
  std::vector<Step> steps;
  const auto end = [&](const W3dOcctProfile &p, bool last) {
    const double height =
        gp_Vec(frame.Location(), profile_plane(p).Location()).Dot(gp_Vec(frame.Direction()));
    Step *here = nullptr;
    for (Step &s : steps) {
      if (std::abs(s.height - height) < 1.0e-7) {
        here = &s;
      }
    }
    if (!here) {
      steps.push_back({height, {}});
      here = &steps.back();
    }
    for (const auto &curve : stretches(p)) {
      CapEdge edge;
      edge.curve = last ? curve : Handle(Geom_BSplineCurve)::DownCast(curve->Reversed());
      edge.up = false;
      const Standard_Integer spans = edge.curve->NbKnots() - 1;
      const int each = edge.curve->Degree() == 1 ? 1 : 6;
      for (Standard_Integer i = 1; i <= spans; ++i) {
        const double a = edge.curve->Knot(i), b = edge.curve->Knot(i + 1);
        for (int k = 0; k < each; ++k) {
          edge.line.push_back(flat(edge.curve->Value(a + (b - a) * k / each)));
        }
      }
      edge.line.push_back(flat(edge.curve->Value(edge.curve->LastParameter())));
      here->edges.push_back(std::move(edge));
    }
  };
  uint32_t first = 0;
  for (uint32_t i = 0; i < run_count; ++i) {
    add_sides(sewing, profiles + first, counts[i]);
    end(profiles[first], false);
    end(profiles[first + counts[i] - 1], true);
    first += counts[i];
  }
  for (Step &s : steps) {
    gp_Ax3 there = frame;
    there.Translate(gp_Vec(frame.Direction()) * s.height);
    add_steps(sewing, s.edges, there);
  }
  return closed_solid(sewing);
}

gp_Vec profile_normal(const W3dOcctProfile &p) { return gp_Vec(profile_plane(p).Direction()); }

} // namespace

int32_t w3d_occt_extrude(W3dOcctContext *ctx, const W3dOcctProfile *profile, double distance,
                         uint32_t *out) {
  if (!profile || distance <= 0.0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  return guarded([&] {
    // A real prism over the profile's own outline. This function did not exist
    // before 2026-09-14: the Rust side turned an extrusion into `create_box` or
    // `create_cylinder` with the profile's two numbers, which is why a sketched
    // polygon came out a 20 x 20 slab that straddled the plane it was drawn on.
    const TopoDS_Face face = profile_face(*profile);
    BRepPrimAPI_MakePrism maker(face, profile_normal(*profile) * distance);
    if (!maker.IsDone()) {
      return fail("the profile could not be extruded");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_revolve(W3dOcctContext *ctx, const W3dOcctProfile *profile,
                         const double *axis_origin, const double *axis_dir, double angle_rad,
                         uint32_t *out) {
  if (!profile || !axis_origin || !axis_dir || angle_rad <= 0.0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  return guarded([&] {
    // The profile turned about the axis, rather than a sphere or a cylinder
    // chosen from the profile's kind and placed at the axis origin. The old
    // version was right for exactly one case — a disc centred on the axis is a
    // sphere — and wrong for every other, including a rectangle, which it made
    // a cylinder of the rectangle's own width.
    const TopoDS_Face face = profile_face(*profile);
    const gp_Ax1 axis(gp_Pnt(axis_origin[0], axis_origin[1], axis_origin[2]),
                      gp_Dir(axis_dir[0], axis_dir[1], axis_dir[2]));
    BRepPrimAPI_MakeRevol maker(face, axis, angle_rad);
    if (!maker.IsDone()) {
      return fail("the profile could not be revolved about that axis");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_sweep(W3dOcctContext *ctx, const W3dOcctProfile *profile, const double *pts,
                       uint32_t pt_count, uint32_t *out) {
  if (!profile || !pts || pt_count < 2) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  return guarded([&] {
    const auto point = [&](uint32_t i) {
      return gp_Pnt(pts[i * 3], pts[i * 3 + 1], pts[i * 3 + 2]);
    };
    const TopoDS_Face face = profile_face(*profile);
    if (pt_count == 2) {
      // A straight path is a prism, which is both cheaper and more robust than
      // a pipe over a two-point spine.
      const gp_Vec along(point(0), point(1));
      if (along.Magnitude() <= 0.0) {
        return W3D_OCCT_ERR_DEGENERATE;
      }
      BRepPrimAPI_MakePrism maker(face, along);
      if (!maker.IsDone()) {
        return fail("the profile could not be swept along that path");
      }
      *out = ctx->store(maker.Shape());
      return W3D_OCCT_OK;
    }
    // A bent path: a polyline spine, and the profile run along it. The path was
    // ignored entirely before 2026-09-14 — every sweep was a box 30 long.
    BRepBuilderAPI_MakePolygon spine;
    for (uint32_t i = 0; i < pt_count; ++i) {
      spine.Add(point(i));
    }
    BRepOffsetAPI_MakePipe maker(spine.Wire(), face);
    maker.Build();
    if (!maker.IsDone()) {
      return fail("the profile could not be piped along that path");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_loft(W3dOcctContext *ctx, const W3dOcctProfile *profiles, uint32_t profile_count,
                      uint32_t *out) {
  if (!profiles || profile_count < 2) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  return guarded([&] {
    // Through the sections, in order, each on its own plane. Both the profiles
    // and the planes were thrown away before 2026-09-14: a loft of anything was
    // a box 20 tall, so a cone came out a cylinder and nothing said so.
    if (can_be_skinned(profiles, profile_count)) {
      *out = ctx->store(skinned(profiles, profile_count));
      return W3D_OCCT_OK;
    }
    BRepOffsetAPI_ThruSections maker(Standard_True /* build a solid */);
    for (uint32_t i = 0; i < profile_count; ++i) {
      maker.AddWire(profile_wire(profiles[i]));
    }
    maker.Build();
    if (!maker.IsDone()) {
      return fail("the sections could not be lofted");
    }
    *out = ctx->store(maker.Shape());
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_stack(W3dOcctContext *ctx, const W3dOcctProfile *profiles, const uint32_t *counts,
                       uint32_t run_count, uint32_t *out) {
  if (!profiles || !counts || run_count == 0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  uint32_t first = 0;
  for (uint32_t i = 0; i < run_count; ++i) {
    if (counts[i] < 2 || profiles[first].kind != 4) {
      return W3D_OCCT_ERR_DEGENERATE;
    }
    for (uint32_t k = first; k < first + counts[i]; ++k) {
      if (profiles[k].kind != 4 || profiles[k].vertex_count != profiles[first].vertex_count) {
        return W3D_OCCT_ERR_DEGENERATE;
      }
    }
    first += counts[i];
  }
  return guarded([&] {
    *out = ctx->store(stacked(profiles, counts, run_count));
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_topology(W3dOcctContext *ctx, uint32_t body, uint32_t *out4) {
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    // Mapped, not explored: an explorer visits an edge once per face that
    // shares it, and reporting twelve edges as twenty-four is the sort of
    // wrong that nothing downstream would notice for months.
    const TopAbs_ShapeEnum kinds[4] = {TopAbs_SOLID, TopAbs_FACE, TopAbs_EDGE,
                                       TopAbs_VERTEX};
    for (int i = 0; i < 4; ++i) {
      TopTools_IndexedMapOfShape map;
      TopExp::MapShapes(*s, kinds[i], map);
      out4[i] = static_cast<uint32_t>(map.Extent());
    }
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_bounds(W3dOcctContext *ctx, uint32_t body, double *out6) {
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    Bnd_Box box;
    // AddOptimal, not Add: the plain version bounds curved surfaces by their
    // control polygon, which on a sphere is visibly larger than the sphere.
    // The contract says a sphere's bounds are 2r across and means it.
    //
    // useShapeTolerance is Standard_False, and that argument cost a conformance
    // failure to get right. Passing True inflates the box by each vertex's and
    // edge's own tolerance — 1e-7 by default — so a 2x4x6 box reported bounds
    // of 2.0000002 across. That is a defensible number for culling, where a
    // conservative box is the safe one, and the wrong answer to "what are this
    // solid's bounds". The contract asks for the geometry; a caller that wants
    // slack can add its own, and one that cannot tell the difference cannot
    // implement snapping.
    //
    // It searches each curved face for its furthest point, and a copied piece
    // has hundreds: minutes for a model. A face is no larger than its control
    // polygon, so one whose polygon is within what is known already is let be.
    struct Curved {
      TopoDS_Face face;
      Bnd_Box polygon;
      double past;
    };
    std::vector<Curved> curved;
    bool faces = false;
    for (TopExp_Explorer exp(*s, TopAbs_FACE); exp.More(); exp.Next(), faces = true) {
      const TopoDS_Face face = TopoDS::Face(exp.Current());
      TopLoc_Location loc;
      const auto surface =
          Handle(Geom_BSplineSurface)::DownCast(BRep_Tool::Surface(face, loc));
      if (surface.IsNull()) {
        BRepBndLib::AddOptimal(face, box, Standard_False, Standard_False);
        continue;
      }
      Curved one{face, {}, 0.0};
      for (Standard_Integer u = 1; u <= surface->NbUPoles(); ++u) {
        for (Standard_Integer v = 1; v <= surface->NbVPoles(); ++v) {
          one.polygon.Add(surface->Pole(u, v).Transformed(loc.Transformation()));
        }
      }
      for (TopExp_Explorer v(face, TopAbs_VERTEX); v.More(); v.Next()) {
        box.Add(BRep_Tool::Pnt(TopoDS::Vertex(v.Current())));
      }
      curved.push_back(std::move(one));
    }
    if (!faces) {
      BRepBndLib::AddOptimal(*s, box, Standard_False, Standard_False);
    }
    const auto past = [&](const Bnd_Box &polygon) {
      const gp_Pnt a = polygon.CornerMin(), b = polygon.CornerMax();
      const gp_Pnt c = box.CornerMin(), d = box.CornerMax();
      double most = 0.0;
      for (int axis = 1; axis <= 3; ++axis) {
        most = std::max({most, c.Coord(axis) - a.Coord(axis), b.Coord(axis) - d.Coord(axis)});
      }
      return most;
    };
    for (Curved &one : curved) {
      one.past = past(one.polygon);
    }
    std::stable_sort(curved.begin(), curved.end(),
                     [](const Curved &a, const Curved &b) { return a.past > b.past; });
    for (const Curved &one : curved) {
      if (past(one.polygon) > 1.0e-9) {
        BRepBndLib::AddOptimal(one.face, box, Standard_False, Standard_False);
      }
    }
    if (box.IsVoid()) {
      return fail("empty bounding box");
    }
    box.SetGap(0.0);
    box.Get(out6[0], out6[1], out6[2], out6[3], out6[4], out6[5]);
    return W3D_OCCT_OK;
  });
}

namespace {

struct MeshBuffers {
  std::vector<float> positions;
  std::vector<float> normals;
  std::vector<uint32_t> indices;
  std::vector<uint32_t> face_of_triangle;
  std::vector<float> line_positions;
  std::vector<uint32_t> line_indices;
  std::vector<uint32_t> edge_of_line;
};

/// The triangles of one face, by the places of their corners.
struct FaceMesh {
  std::vector<gp_Pnt> points;
  std::vector<std::array<int, 3>> triangles;
};

using Place = std::array<float, 3>;

Place place_of(const gp_Pnt &p) {
  // `+ 0.0f` so that the two zeros are one place.
  return {static_cast<float>(p.X()) + 0.0f, static_cast<float>(p.Y()) + 0.0f,
          static_cast<float>(p.Z()) + 0.0f};
}

/// The points each loop of a face goes through, as its neighbours have them.
/// Empty when they are not to be had. `beside` has the faces of this solid at
/// each edge: a cut leaves edges that other solids have too, meshed otherwise.
std::vector<std::vector<gp_Pnt>>
loops_of(const TopoDS_Face &face, const TopTools_IndexedDataMapOfShapeListOfShape &beside) {
  std::vector<std::vector<gp_Pnt>> loops;
  const TopoDS_Face ahead = TopoDS::Face(face.Oriented(TopAbs_FORWARD));
  for (TopExp_Explorer w(ahead, TopAbs_WIRE); w.More(); w.Next()) {
    const TopoDS_Wire wire = TopoDS::Wire(w.Current());
    size_t edges = 0, seen = 0;
    for (TopExp_Explorer e(wire, TopAbs_EDGE); e.More(); e.Next()) {
      ++edges;
    }
    std::vector<gp_Pnt> loop;
    for (BRepTools_WireExplorer e(wire, ahead); e.More(); e.Next(), ++seen) {
      TopLoc_Location loc;
      Handle(Poly_Triangulation) tri;
      Handle(Poly_PolygonOnTriangulation) poly;
      const auto look = [&](const TopoDS_Face &from) {
        tri = BRep_Tool::Triangulation(from, loc);
        if (!tri.IsNull()) {
          poly = BRep_Tool::PolygonOnTriangulation(e.Current(), tri, loc);
        }
      };
      if (const TopTools_ListOfShape *faces = beside.Seek(e.Current())) {
        for (TopTools_ListIteratorOfListOfShape f(*faces); f.More() && poly.IsNull(); f.Next()) {
          if (!f.Value().IsSame(face)) {
            look(TopoDS::Face(f.Value()));
          }
        }
      }
      if (poly.IsNull()) {
        look(face);
      }
      if (poly.IsNull()) {
        return {};
      }
      const int n = poly->NbNodes();
      const bool back = e.Current().Orientation() == TopAbs_REVERSED;
      for (int i = 1; i < n; ++i) {
        loop.push_back(
            tri->Node(poly->Node(back ? n + 1 - i : i)).Transformed(loc.Transformation()));
      }
    }
    if (seen != edges) {
      return {};
    }
    loops.push_back(std::move(loop));
  }
  return loops;
}

/// Whether what the triangles of a face end at is what goes round it, point by
/// point. Where it is not, the solid has a hole there.
bool fills(const FaceMesh &mesh, const std::vector<std::vector<gp_Pnt>> &loops) {
  std::map<Place, int> ids;
  const auto id = [&](const gp_Pnt &p) {
    return ids.emplace(place_of(p), static_cast<int>(ids.size())).first->second;
  };
  std::map<std::pair<int, int>, int> sides;
  const auto side = [&](int a, int b, int by) {
    if (a != b) {
      sides[{std::min(a, b), std::max(a, b)}] += a < b ? by : -by;
    }
  };
  std::vector<int> at;
  for (const gp_Pnt &p : mesh.points) {
    at.push_back(id(p));
  }
  for (const auto &t : mesh.triangles) {
    for (int k = 0; k < 3; ++k) {
      side(at[t[k]], at[t[(k + 1) % 3]], 1);
    }
  }
  for (const auto &loop : loops) {
    for (size_t i = 0; i < loop.size(); ++i) {
      side(id(loop[i]), id(loop[(i + 1) % loop.size()]), -1);
    }
  }
  return std::all_of(sides.begin(), sides.end(), [](const auto &s) { return s.second == 0; });
}

/// Fills a flat face from what goes round it and nothing else, every point of
/// which is a corner of it. False when what goes round it crosses itself by
/// more than `sag`.
bool filled(const gp_Ax3 &plane, const std::vector<std::vector<gp_Pnt>> &loops, double sag,
            FaceMesh &out) {
  out = {};
  std::vector<gp_Pnt2d> flat;
  std::vector<std::vector<int>> rings;
  const auto area = [&](const std::vector<int> &ring) {
    double sum = 0.0;
    for (size_t i = 0; i < ring.size(); ++i) {
      const gp_Pnt2d &a = flat[ring[i]], &b = flat[ring[(i + 1) % ring.size()]];
      sum += (a.X() * b.Y() - b.X() * a.Y()) / 2.0;
    }
    return sum;
  };
  for (const auto &loop : loops) {
    std::vector<int> ring;
    for (const gp_Pnt &p : loop) {
      const gp_Vec v(plane.Location(), p);
      ring.push_back(static_cast<int>(flat.size()));
      out.points.push_back(p);
      flat.emplace_back(v.Dot(gp_Vec(plane.XDirection())), v.Dot(gp_Vec(plane.YDirection())));
    }
    if (ring.size() >= 3) {
      rings.push_back(std::move(ring));
    }
  }
  if (rings.empty()) {
    return false;
  }
  // The largest goes round the others.
  std::swap(rings[0], *std::max_element(rings.begin(), rings.end(), [&](const auto &a, const auto &b) {
    return std::abs(area(a)) < std::abs(area(b));
  }));
  const auto cross = [&](int a, int b, int c) {
    const gp_Pnt2d &p = flat[a], &q = flat[b], &r = flat[c];
    return (q.X() - p.X()) * (r.Y() - p.Y()) - (q.Y() - p.Y()) * (r.X() - p.X());
  };
  const auto same = [&](int a, int b) {
    return a == b || place_of(out.points[a]) == place_of(out.points[b]);
  };
  // As one: from each hole to the nearest point there is that can be seen from
  // it, and back.
  std::vector<int> &round = rings[0];
  std::vector<std::vector<int>> holes(rings.begin() + 1, rings.end());
  while (!holes.empty()) {
    struct Bridge {
      size_t hole, from, to;
      double far;
    };
    std::vector<Bridge> ways;
    for (size_t h = 0; h < holes.size(); ++h) {
      for (size_t i = 0; i < holes[h].size(); ++i) {
        for (size_t k = 0; k < round.size(); ++k) {
          const double far = flat[holes[h][i]].SquareDistance(flat[round[k]]);
          ways.push_back({h, i, k, far});
        }
      }
    }
    std::stable_sort(ways.begin(), ways.end(),
                     [](const Bridge &a, const Bridge &b) { return a.far < b.far; });
    const auto crossed = [&](int a, int b, const std::vector<int> &ring) {
      for (size_t i = 0; i < ring.size(); ++i) {
        const int p = ring[i], q = ring[(i + 1) % ring.size()];
        if (same(p, a) || same(p, b) || same(q, a) || same(q, b)) {
          continue;
        }
        if ((cross(a, b, p) > 0.0) != (cross(a, b, q) > 0.0) &&
            (cross(p, q, a) > 0.0) != (cross(p, q, b) > 0.0)) {
          return true;
        }
      }
      return false;
    };
    // Inside the corner it leaves, for the same place may be there twice.
    const auto within = [&](const std::vector<int> &ring, size_t k, int to) {
      const int a = ring[(k + ring.size() - 1) % ring.size()], b = ring[k],
                c = ring[(k + 1) % ring.size()];
      return cross(a, b, c) > 0.0 ? cross(a, b, to) > 0.0 && cross(b, c, to) > 0.0
                                  : cross(a, b, to) > 0.0 || cross(b, c, to) > 0.0;
    };
    const auto way = std::find_if(ways.begin(), ways.end(), [&](const Bridge &w) {
      const int a = holes[w.hole][w.from], b = round[w.to];
      return (same(a, b) || (within(round, w.to, a) && within(holes[w.hole], w.from, b))) &&
             !crossed(a, b, round) && std::none_of(holes.begin(), holes.end(), [&](const auto &h) {
               return crossed(a, b, h);
             });
    });
    if (way == ways.end()) {
      return false;
    }
    std::vector<int> in = holes[way->hole];
    std::rotate(in.begin(), in.begin() + static_cast<std::ptrdiff_t>(way->from), in.end());
    in.push_back(in.front());
    in.push_back(round[way->to]);
    round.insert(round.begin() + static_cast<std::ptrdiff_t>(way->to) + 1, in.begin(), in.end());
    holes.erase(holes.begin() + static_cast<std::ptrdiff_t>(way->hole));
  }
  const double inside = std::abs(area(round));
  double length = 0.0;
  for (size_t i = 0; i < round.size(); ++i) {
    length += flat[round[i]].Distance(flat[round[(i + 1) % round.size()]]);
  }
  // Corner by corner, the ones that are least of a sliver first.
  const auto fits = [&](size_t i) {
    const size_t n = round.size();
    const int a = round[(i + n - 1) % n], b = round[i], c = round[(i + 1) % n];
    const double twice = cross(a, b, c);
    if (twice <= 0.0) {
      return -1.0;
    }
    for (size_t k = 0; k < n; ++k) {
      const int p = round[k];
      if (same(p, a) || same(p, b) || same(p, c)) {
        continue;
      }
      if (cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0) {
        return -1.0;
      }
    }
    const double longest = std::max({flat[a].SquareDistance(flat[b]), flat[b].SquareDistance(flat[c]),
                                     flat[c].SquareDistance(flat[a])});
    return twice / longest;
  };
  std::vector<double> good(round.size());
  for (size_t i = 0; i < round.size(); ++i) {
    good[i] = fits(i);
  }
  while (round.size() > 3) {
    size_t best = 0;
    for (size_t i = 1; i < round.size(); ++i) {
      best = good[i] > good[best] ? i : best;
    }
    if (good[best] <= 0.0) {
      // It crosses itself. The least there is to go over twice, then.
      double least = std::numeric_limits<double>::infinity();
      for (size_t i = 0; i < round.size(); ++i) {
        const size_t n = round.size();
        const double twice = std::abs(cross(round[(i + n - 1) % n], round[i], round[(i + 1) % n]));
        if (twice < least) {
          least = twice;
          best = i;
        }
      }
    }
    const size_t n = round.size();
    out.triangles.push_back({round[(best + n - 1) % n], round[best], round[(best + 1) % n]});
    round.erase(round.begin() + static_cast<std::ptrdiff_t>(best));
    good.erase(good.begin() + static_cast<std::ptrdiff_t>(best));
    // What was in the way of others may be gone, and that is only the corner
    // that went: only those that had none looked at again.
    for (size_t i = 0; i < round.size(); ++i) {
      const bool beside = i == best % round.size() || i == (best + round.size() - 1) % round.size();
      if (beside || good[i] < 0.0) {
        good[i] = fits(i);
      }
    }
  }
  out.triangles.push_back({round[0], round[1], round[2]});
  // What is gone over twice is no more than a mesh may be off along its edge.
  double all = 0.0;
  for (const auto &[a, b, c] : out.triangles) {
    all += std::abs(cross(a, b, c)) / 2.0;
  }
  return all - inside <= sag * length;
}

} // namespace

int32_t w3d_occt_tessellate(W3dOcctContext *ctx, uint32_t body, double sag,
                            double angle, W3dOcctMesh *out) {
  const TopoDS_Shape *s = ctx->find(body);
  if (!s) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    TopoDS_Shape shape = *s;
    // Not parallel. Determinism is a product property here — the same document
    // must tessellate identically on every machine — and it is worth more than
    // the wall-clock of a display mesh.
    BRepMesh_IncrementalMesh mesher(shape, sag, Standard_False, angle,
                                    Standard_False);
    if (!mesher.IsDone()) {
      return fail("meshing did not complete");
    }

    TopTools_IndexedDataMapOfShapeListOfShape beside;
    TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, beside);
    auto *buf = new MeshBuffers();
    uint32_t face_index = 0;
    for (TopExp_Explorer exp(shape, TopAbs_FACE); exp.More();
         exp.Next(), ++face_index) {
      const TopoDS_Face face = TopoDS::Face(exp.Current());
      TopLoc_Location loc;
      const Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(face, loc);
      const bool reversed = face.Orientation() == TopAbs_REVERSED;
      FaceMesh mesh;
      if (!tri.IsNull()) {
        const gp_Trsf placement = loc.Transformation();
        for (int i = 1; i <= tri->NbNodes(); ++i) {
          mesh.points.push_back(tri->Node(i).Transformed(placement));
        }
        for (int t = 1; t <= tri->NbTriangles(); ++t) {
          int a = 0, b = 0, c = 0;
          tri->Triangle(t).Get(a, b, c);
          mesh.triangles.push_back({a - 1, b - 1, c - 1});
        }
      }
      // On a flat face with much round it the mesher now and then leaves out a
      // point, or the face, and says that it is done all the same.
      const BRepAdaptor_Surface surface(face);
      if (surface.GetType() == GeomAbs_Plane) {
        const auto loops = loops_of(face, beside);
        gp_Ax3 plane = surface.Plane().Position();
        if (!plane.Direct()) {
          plane.YReverse();
          plane.ZReverse();
        }
        FaceMesh whole;
        if (!loops.empty() && !fills(mesh, loops)) {
          if (filled(plane, loops, sag, whole) && fills(whole, loops)) {
            mesh = std::move(whole);
          }
        }
      }
      if (mesh.triangles.empty()) {
        continue;
      }
      const uint32_t base = static_cast<uint32_t>(buf->positions.size() / 3);
      for (const gp_Pnt &p : mesh.points) {
        buf->positions.push_back(static_cast<float>(p.X()));
        buf->positions.push_back(static_cast<float>(p.Y()));
        buf->positions.push_back(static_cast<float>(p.Z()));
        buf->normals.insert(buf->normals.end(), {0.0f, 0.0f, 0.0f});
      }

      for (auto [a, b, c] : mesh.triangles) {
        if (reversed) {
          std::swap(b, c);
        }
        const uint32_t ia = base + static_cast<uint32_t>(a);
        const uint32_t ib = base + static_cast<uint32_t>(b);
        const uint32_t ic = base + static_cast<uint32_t>(c);
        buf->indices.insert(buf->indices.end(), {ia, ib, ic});
        buf->face_of_triangle.push_back(face_index);

        // Accumulate the geometric normal onto each corner. Faces do not share
        // nodes in an OCCT triangulation, so this smooths within a face and
        // leaves a hard edge between faces — which is what a CAD model wants
        // without any crease-angle heuristic.
        const float *pa = &buf->positions[ia * 3];
        const float *pb = &buf->positions[ib * 3];
        const float *pc = &buf->positions[ic * 3];
        const float ux = pb[0] - pa[0], uy = pb[1] - pa[1], uz = pb[2] - pa[2];
        const float vx = pc[0] - pa[0], vy = pc[1] - pa[1], vz = pc[2] - pa[2];
        const float nx = uy * vz - uz * vy;
        const float ny = uz * vx - ux * vz;
        const float nz = ux * vy - uy * vx;
        for (uint32_t idx : {ia, ib, ic}) {
          buf->normals[idx * 3 + 0] += nx;
          buf->normals[idx * 3 + 1] += ny;
          buf->normals[idx * 3 + 2] += nz;
        }
      }
    }

    for (size_t i = 0; i + 2 < buf->normals.size(); i += 3) {
      const float len = std::sqrt(buf->normals[i] * buf->normals[i] +
                                  buf->normals[i + 1] * buf->normals[i + 1] +
                                  buf->normals[i + 2] * buf->normals[i + 2]);
      if (len > 0.0f) {
        buf->normals[i] /= len;
        buf->normals[i + 1] /= len;
        buf->normals[i + 2] /= len;
      } else {
        // A degenerate triangle fan gave no direction. Say so with a valid
        // unit vector rather than shipping NaNs into a vertex buffer.
        buf->normals[i + 2] = 1.0f;
      }
    }

    TopTools_IndexedMapOfShape edge_map;
    TopExp::MapShapes(shape, TopAbs_EDGE, edge_map);
    for (int e = 1; e <= edge_map.Extent(); ++e) {
      const TopoDS_Edge edge = TopoDS::Edge(edge_map(e));
      TopLoc_Location loc;
      const Handle(Poly_Polygon3D) poly = BRep_Tool::Polygon3D(edge, loc);
      if (!poly.IsNull()) {
        const gp_Trsf placement = loc.Transformation();
        const TColgp_Array1OfPnt &nodes = poly->Nodes();
        const uint32_t base = static_cast<uint32_t>(buf->line_positions.size() / 3);
        for (int i = nodes.Lower(); i <= nodes.Upper(); ++i) {
          gp_Pnt p = nodes.Value(i);
          p.Transform(placement);
          buf->line_positions.push_back(static_cast<float>(p.X()));
          buf->line_positions.push_back(static_cast<float>(p.Y()));
          buf->line_positions.push_back(static_cast<float>(p.Z()));
        }
        for (int i = 0; i < nodes.Length() - 1; ++i) {
          buf->line_indices.push_back(base + i);
          buf->line_indices.push_back(base + i + 1);
          buf->edge_of_line.push_back(static_cast<uint32_t>(e - 1));
        }
      } else {
        Handle(Poly_Triangulation) tri;
        Handle(Poly_PolygonOnTriangulation) poly_tri;
        BRep_Tool::PolygonOnTriangulation(edge, poly_tri, tri, loc);
        if (!poly_tri.IsNull() && !tri.IsNull()) {
          const gp_Trsf placement = loc.Transformation();
          const TColStd_Array1OfInteger &nodes = poly_tri->Nodes();
          const uint32_t base = static_cast<uint32_t>(buf->line_positions.size() / 3);
          for (int i = nodes.Lower(); i <= nodes.Upper(); ++i) {
            gp_Pnt p = tri->Node(nodes.Value(i));
            p.Transform(placement);
            buf->line_positions.push_back(static_cast<float>(p.X()));
            buf->line_positions.push_back(static_cast<float>(p.Y()));
            buf->line_positions.push_back(static_cast<float>(p.Z()));
          }
          for (int i = 0; i < nodes.Length() - 1; ++i) {
            buf->line_indices.push_back(base + i);
            buf->line_indices.push_back(base + i + 1);
            buf->edge_of_line.push_back(static_cast<uint32_t>(e - 1));
          }
        }
      }
    }

    out->positions = buf->positions.data();
    out->normals = buf->normals.data();
    out->indices = buf->indices.data();
    out->face_of_triangle = buf->face_of_triangle.data();
    out->line_positions = buf->line_positions.data();
    out->line_indices = buf->line_indices.data();
    out->edge_of_line = buf->edge_of_line.data();
    out->vertex_count = static_cast<uint32_t>(buf->positions.size() / 3);
    out->triangle_count = static_cast<uint32_t>(buf->face_of_triangle.size());
    out->line_vertex_count = static_cast<uint32_t>(buf->line_positions.size() / 3);
    out->line_segment_count = static_cast<uint32_t>(buf->line_indices.size() / 2);
    out->owner = buf;
    return W3D_OCCT_OK;
  });
}

void w3d_occt_mesh_free(W3dOcctMesh *mesh) {
  if (mesh && mesh->owner) {
    delete static_cast<MeshBuffers *>(mesh->owner);
    std::memset(mesh, 0, sizeof(*mesh));
  }
}

int32_t w3d_occt_save_body(W3dOcctContext *ctx, uint32_t body,
                           W3dOcctBytes *out) {
  const TopoDS_Shape *shape = ctx->find(body);
  if (!shape) {
    return W3D_OCCT_ERR_UNKNOWN_BODY;
  }
  return guarded([&] {
    std::ostringstream stream;
    // OCCT's own BREP. Not an interchange format and not pretending to be:
    // the header says so, and a document records `occt-brep-1` beside it.
    BRepTools::Write(*shape, stream);
    auto *owned = new std::string(stream.str());
    if (owned->empty()) {
      delete owned;
      return fail("BRepTools::Write produced nothing");
    }
    out->data = reinterpret_cast<const uint8_t *>(owned->data());
    out->len = static_cast<uint32_t>(owned->size());
    out->owner = owned;
    return W3D_OCCT_OK;
  });
}

int32_t w3d_occt_load_body(W3dOcctContext *ctx, const uint8_t *data,
                           uint32_t len, uint32_t *out) {
  if (!data || len == 0) {
    return W3D_OCCT_ERR_UNSUPPORTED;
  }
  // BREP carries this signature near the start — "\nCASCADE Topology V3, (c)
  // Open Cascade" on 7.6, with the version digit varying. Searching a window
  // rather than matching at offset zero is deliberate: the leading newline and
  // the version are both things OCCT has changed before.
  //
  // Checking it here is what lets a caller tell "these are another kernel's
  // bytes" from "these are ours and broken", because BRepTools::Read reports
  // both the same way — it simply leaves the shape null.
  static const char kSignature[] = "CASCADE Topology";
  const size_t window = len < 64 ? len : 64;
  const char *begin = reinterpret_cast<const char *>(data);
  if (std::string(begin, window).find(kSignature) == std::string::npos) {
    return W3D_OCCT_ERR_UNSUPPORTED;
  }
  return guarded([&] {
    std::istringstream stream(
        std::string(reinterpret_cast<const char *>(data), len));
    TopoDS_Shape shape;
    BRep_Builder builder;
    BRepTools::Read(shape, stream, builder);
    if (shape.IsNull()) {
      return fail("the BREP data did not describe a shape");
    }
    *out = ctx->store(shape);
    return W3D_OCCT_OK;
  });
}

void w3d_occt_bytes_free(W3dOcctBytes *bytes) {
  if (bytes && bytes->owner) {
    delete static_cast<std::string *>(bytes->owner);
    std::memset(bytes, 0, sizeof(*bytes));
  }
}

namespace {

// Everything STEP needs that is not per-context, and all of it is global to
// the *process*: `Interface_Static` is one settings table for the whole
// program, and OCCT's diagnostics go to one default messenger. So both
// directions take this lock. It is the only lock in the shim, and the header
// says so where somebody parallelising tessellation will read it.
std::mutex g_step_lock;

/// Catches OCCT's own diagnostics instead of letting them reach stdout.
///
/// The STEP reader reports a syntax error by *printing* it — "Line 2:
/// Incorrect syntax: unexpected TYPE" — and returning a status code with no
/// detail in it. So the choice is between a library writing to somebody's
/// terminal and catching what it writes. Caught, it becomes the message behind
/// W3D_OCCT_ERR_FAILED, which is where a user can actually read it; and the
/// transfer statistics OCCT prints on every export stop existing, which they
/// should, because a browser console is not a log file.
class Collector : public Message_Printer {
public:
  mutable std::string text;

protected:
  void send(const TCollection_AsciiString &message,
            const Message_Gravity gravity) const override {
    if (gravity < Message_Warning) {
      return; // statistics and progress: noise, and not ours to print
    }
    if (!text.empty()) {
      text += "; ";
    }
    text += message.ToCString();
  }
};

// Installs a Collector for the duration of a scope and puts the real printers
// back afterwards, including when an OCCT exception unwinds through it.
struct Diagnostics {
  Handle(Collector) collector;
  Message_SequenceOfPrinters saved;

  Diagnostics() : collector(new Collector) {
    Message_SequenceOfPrinters &printers =
        Message::DefaultMessenger()->ChangePrinters();
    saved = printers;
    printers.Clear();
    printers.Append(collector);
  }

  ~Diagnostics() {
    Message::DefaultMessenger()->ChangePrinters() = saved;
  }

  // What OCCT said, or `fallback` when it said nothing. An error with no
  // sentence in it is the failure mode this whole class exists to avoid.
  std::string say(const char *fallback) const {
    return collector->text.empty() ? std::string(fallback) : collector->text;
  }
};

} // namespace

int32_t w3d_occt_export_step(W3dOcctContext *ctx, const uint32_t *bodies,
                             uint32_t count, W3dOcctBytes *out) {
  if (!bodies || count == 0) {
    return W3D_OCCT_ERR_DEGENERATE;
  }
  // Every handle resolved before a byte is written, so a stale one is a
  // refusal rather than a file with half a document in it.
  std::vector<TopoDS_Shape> shapes;
  shapes.reserve(count);
  for (uint32_t i = 0; i < count; ++i) {
    const TopoDS_Shape *shape = ctx->find(bodies[i]);
    if (!shape) {
      return W3D_OCCT_ERR_UNKNOWN_BODY;
    }
    shapes.push_back(*shape);
  }

  return guarded([&] {
    const std::lock_guard<std::mutex> lock(g_step_lock);
    const Diagnostics diagnostics;

    // Millimetres. The document above has no units at all — a number in it is
    // just a number — so exporting is the moment somebody has to decide what
    // those numbers meant, and this is that decision, stated in the file where
    // the receiving program will read it. The import side states the same one.
    Interface_Static::SetCVal("write.step.unit", "MM");
    // AP214 IS. AP242 is the newer schema and the one to move to when there is
    // anything in a document worth carrying that AP214 cannot hold — colours,
    // assemblies, tolerances. Today there is not, and AP214 is what every
    // program in the list this format exists to reach has read for twenty
    // years.
    Interface_Static::SetIVal("write.step.schema", 4);

    STEPControl_Writer writer;
    for (const TopoDS_Shape &shape : shapes) {
      if (writer.Transfer(shape, STEPControl_AsIs) != IFSelect_RetDone) {
        return fail(diagnostics.say("OpenCASCADE would not transfer the shape "
                                    "to STEP").c_str());
      }
    }

    Handle(StepData_StepModel) model = writer.Model();
    // Who wrote it. Not decoration: the first question asked about a STEP file
    // that opens badly somewhere else is which program produced it, and the
    // default answer here is "Open CASCADE Shape Model", which is a true
    // statement about the library and a useless one about the program.
    APIHeaderSection_MakeHeader header(model);
    header.SetName(new TCollection_HAsciiString("3dworld"));
    header.SetOriginatingSystem(new TCollection_HAsciiString("3dworld"));
    header.Apply(model);

    // Written to a stream rather than through STEPControl_Writer::Write, which
    // only takes a filename. The trait returns bytes because the browser needs
    // bytes — there is no filesystem to write to there — and a temporary file
    // on the way out would be a filesystem dependency inside the kernel.
    StepData_StepWriter step(model);
    step.SendModel(StepAP214::Protocol());
    std::ostringstream stream;
    if (!step.Print(stream)) {
      return fail(diagnostics.say("the STEP writer produced nothing").c_str());
    }
    auto *owned = new std::string(stream.str());
    if (owned->empty()) {
      delete owned;
      return fail("the STEP writer produced nothing");
    }
    out->data = reinterpret_cast<const uint8_t *>(owned->data());
    out->len = static_cast<uint32_t>(owned->size());
    out->owner = owned;
    return W3D_OCCT_OK;
  });
}

namespace {

struct OcctImportOwner {
  std::vector<uint32_t> ids;
  std::vector<std::string> names_str;
  std::vector<const char *> names_ptr;
  std::vector<uint32_t> parents;
  std::vector<std::string> assembly_names_str;
  std::vector<const char *> assembly_names_ptr;
  std::vector<uint32_t> assembly_parents;
};

/// One solid placement found in the file, and where it sat.
struct FoundSolid {
  TopoDS_Shape shape;
  std::string name;
  uint32_t parent;
};

/// An interior node of the file's assembly tree.
struct FoundAssembly {
  std::string name;
  uint32_t parent;
};

/// The name a *file* gave a label, and nothing OpenCASCADE invented.
///
/// XDE names an instance label that the file left unnamed after the label it
/// refers to — `=>[0:1:1:11]` — which is a debugging aid and not a product
/// name. It reached the Outliner as a node called `=>[0:1:1:11]` until this
/// function started refusing it.
std::string label_name(const TDF_Label &label) {
  Handle(TDataStd_Name) attr;
  if (!label.IsNull() && label.FindAttribute(TDataStd_Name::GetID(), attr)) {
    std::string name = TCollection_AsciiString(attr->Get()).ToCString();
    if (name.rfind("=>", 0) == 0) {
      return {};
    }
    return name;
  }
  return {};
}

/// Whether a label's components are an *arrangement* — a subassembly holding
/// parts — or one product's several shape representations.
///
/// XDE marks both as assemblies, and this is the distinction it does not draw.
/// Pro/ENGINEER writes every part in the AS1 sample as a product holding two
/// representations, a `SOLID` and a `COMPOUND`, so `BOLT` arrives as an
/// "assembly" of two unnamed instances. Taken at face value that puts a group
/// node around every single part, names the part's own body after nothing, and
/// turns a tree of ten assemblies into one of twenty-eight.
///
/// The signal is the *names*: a file names the components of a real assembly,
/// because that is how a user refers to them, and leaves the representations of
/// one product unnamed. So a label holds structure when at least one component
/// carries a name the file wrote.
///
/// It is a judgement about how STEP is written rather than a rule STEP states,
/// and what it costs when it is wrong is bounded and worth knowing: an assembly
/// whose components a file left *entirely* unnamed collapses into one node.
/// Every solid under it still arrives, still in the right place — only the one
/// level of structure is lost, and there was no name in the file to label it
/// with anyway.
bool holds_structure(const TDF_LabelSequence &components) {
  for (int c = 1; c <= components.Length(); ++c) {
    if (!label_name(components.Value(c)).empty()) {
      return true;
    }
  }
  return false;
}

} // namespace

int32_t w3d_occt_import_step(W3dOcctContext *ctx, const uint8_t *data,
                             uint32_t len, W3dOcctImport *out) {
  if (!data || len == 0) {
    return fail("no bytes: not a STEP file");
  }
  return guarded([&] {
    const std::lock_guard<std::mutex> lock(g_step_lock);
    const Diagnostics diagnostics;

    // The unit STEP is converted *to*, and the same one export states. A file
    // in inches arrives scaled, which is the whole point of a file carrying
    // its unit.
    Interface_Static::SetCVal("xstep.cascade.unit", "MM");

    std::vector<FoundSolid> solids;
    std::vector<FoundAssembly> assemblies;
    uint32_t faces = 0;

    // Try XDE / CAF reader first to extract product names and assembly hierarchy
    Handle(TDocStd_Document) doc = new TDocStd_Document("XmlXCAF");
    STEPCAFControl_Reader caf_reader;
    caf_reader.SetColorMode(Standard_True);
    caf_reader.SetNameMode(Standard_True);
    caf_reader.SetLayerMode(Standard_True);

    std::istringstream stream(
        std::string(reinterpret_cast<const char *>(data), len));

    if (caf_reader.ChangeReader().ReadStream("w3d", stream) == IFSelect_RetDone &&
        caf_reader.Transfer(doc)) {
      Handle(XCAFDoc_ShapeTool) shape_tool =
          XCAFDoc_DocumentTool::ShapeTool(doc->Main());
      TDF_LabelSequence free_shapes;
      shape_tool->GetFreeShapes(free_shapes);

      // Walks the XDE tree, emitting a solid where the tree has a part and an
      // assembly entry where it has structure — and emitting each solid
      // **once**.
      //
      // The walk this replaced did neither. It took the solids of every label
      // it met, and an assembly's label holds a compound of its whole subtree,
      // so every solid was emitted again for each ancestor above it: the AS1
      // assembly's eighteen placements arrived as thirty-six bodies, eighteen
      // of them named after the root product. And it recursed with
      // `GetComponents` on a component, which is a *reference* and has no
      // components of its own — the structure lives on the label it refers to
      // — so the walk stopped one level down and the names of the parts
      // themselves (L_BRACKET, NUT, BOLT) never left the file.
      //
      // `location` is why this cannot just take the top compound and be done.
      // A component's placement is relative to the assembly holding it, so the
      // global position of a bolt is the product of every location on the way
      // down. The old walk got that for free by reading solids out of the root
      // compound, where OCCT had already applied them; a walk that visits
      // parts has to carry it.
      auto walk = [&](auto self, const TDF_Label &label, uint32_t parent,
                      const TopLoc_Location &location) -> void {
        std::string name = label_name(label);
        TDF_Label target = label;
        TopLoc_Location here = location;

        if (XCAFDoc_ShapeTool::IsReference(label)) {
          here = location * XCAFDoc_ShapeTool::GetLocation(label);
          TDF_Label referred;
          if (XCAFDoc_ShapeTool::GetReferredShape(label, referred)) {
            target = referred;
            // The instance's name first, because that is what a file calls
            // this placement of the part, and the part's own name when the
            // placement has none.
            if (name.empty()) {
              name = label_name(referred);
            }
          }
        }

        TDF_LabelSequence components;
        const bool interior = XCAFDoc_ShapeTool::GetComponents(target, components) &&
                              components.Length() > 0 && holds_structure(components);

        if (interior) {
          const uint32_t me = static_cast<uint32_t>(assemblies.size());
          assemblies.push_back({name, parent});
          for (int c = 1; c <= components.Length(); ++c) {
            self(self, components.Value(c), me, here);
          }
          return;
        }

        // A leaf: this is a part, and its solids are the bodies. The shape
        // comes from the referred label in its own coordinates and is moved
        // into the world by the locations gathered on the way here.
        TopoDS_Shape shape = shape_tool->GetShape(target);
        if (shape.IsNull()) {
          return;
        }
        shape.Move(here);
        for (TopExp_Explorer e(shape, TopAbs_SOLID); e.More(); e.Next()) {
          solids.push_back({e.Current(), name, parent});
        }
        TopTools_IndexedMapOfShape map;
        TopExp::MapShapes(shape, TopAbs_FACE, map);
        faces += static_cast<uint32_t>(map.Extent());
      };

      for (int i = 1; i <= free_shapes.Length(); ++i) {
        walk(walk, free_shapes.Value(i), W3D_OCCT_NO_PARENT, TopLoc_Location());
      }
    }

    // Fallback to standard STEPControl_Reader if XDE yielded no solids
    if (solids.empty()) {
      STEPControl_Reader reader;
      std::istringstream stream_fallback(
          std::string(reinterpret_cast<const char *>(data), len));
      if (reader.ReadStream("w3d", stream_fallback) != IFSelect_RetDone) {
        return fail(diagnostics.say("not a STEP file").c_str());
      }
      reader.TransferRoots();
      for (int i = 1; i <= reader.NbShapes(); ++i) {
        const TopoDS_Shape shape = reader.Shape(i);
        for (TopExp_Explorer e(shape, TopAbs_SOLID); e.More(); e.Next()) {
          solids.push_back({e.Current(), "", W3D_OCCT_NO_PARENT});
        }
        TopTools_IndexedMapOfShape map;
        TopExp::MapShapes(shape, TopAbs_FACE, map);
        faces += static_cast<uint32_t>(map.Extent());
      }
    }

    if (solids.empty()) {
      std::ostringstream why;
      why << "the STEP file has no solids in it: " << faces
          << (faces == 1 ? " face, and no closed volume"
                         : " faces, and no closed volume");
      return fail(why.str().c_str());
    }

    auto *owner = new OcctImportOwner();
    owner->ids.reserve(solids.size());
    owner->names_str.reserve(solids.size());
    owner->names_ptr.reserve(solids.size());
    owner->parents.reserve(solids.size());

    for (const auto &item : solids) {
      owner->ids.push_back(ctx->store(item.shape));
      owner->names_str.push_back(item.name);
      owner->parents.push_back(item.parent);
    }
    for (const auto &s : owner->names_str) {
      owner->names_ptr.push_back(s.empty() ? nullptr : s.c_str());
    }
    owner->assembly_names_str.reserve(assemblies.size());
    owner->assembly_names_ptr.reserve(assemblies.size());
    owner->assembly_parents.reserve(assemblies.size());
    for (const auto &item : assemblies) {
      owner->assembly_names_str.push_back(item.name);
      owner->assembly_parents.push_back(item.parent);
    }
    for (const auto &s : owner->assembly_names_str) {
      owner->assembly_names_ptr.push_back(s.empty() ? nullptr : s.c_str());
    }

    out->ids = owner->ids.data();
    out->names = owner->names_ptr.data();
    out->parents = owner->parents.data();
    out->len = static_cast<uint32_t>(owner->ids.size());
    out->assembly_names = owner->assembly_names_ptr.data();
    out->assembly_parents = owner->assembly_parents.data();
    out->assemblies = static_cast<uint32_t>(owner->assembly_names_ptr.size());
    out->owner = owner;
    return W3D_OCCT_OK;
  });
}

void w3d_occt_import_free(W3dOcctImport *imported) {
  if (imported && imported->owner) {
    delete static_cast<OcctImportOwner *>(imported->owner);
    std::memset(imported, 0, sizeof(*imported));
  }
}

const char *w3d_occt_last_error(void) { return g_last_error.c_str(); }

uint32_t w3d_occt_live_bodies(const W3dOcctContext *ctx) {
  return static_cast<uint32_t>(ctx->bodies.size());
}

} // extern "C"
