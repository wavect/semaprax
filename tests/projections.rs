//! Generated reports, schemas, manifests and foreign-surface projections: the
//! deterministic artifacts a verified program projects out of the semantic
//! graph, and the shims and descriptors that carry it across a boundary.
//!
//! One harness binary for the projection subject. Each module below was its own
//! integration test binary and every one statically linked the whole compiler,
//! so the family cost fourteen executables to express one subject. The modules
//! stay independent by reserving private fixture directories and checking
//! only their own output.
//!
//! `mod` in a test crate root resolves against `tests/`, so each module names
//! its file explicitly.

#[path = "projections/assurance_diff.rs"]
mod assurance_diff;
#[path = "projections/assurance_manifest.rs"]
mod assurance_manifest;
#[path = "projections/build_matrix.rs"]
mod build_matrix;
#[path = "support/calculator_project.rs"]
mod calculator_project;
#[path = "projections/capability_manifest.rs"]
mod capability_manifest;
#[path = "projections/cxx_package.rs"]
mod cxx_package;
#[path = "projections/cxx_shim_projection.rs"]
mod cxx_shim_projection;
#[path = "projections/diagnostic_pages.rs"]
mod diagnostic_pages;
#[path = "projections/doc_projection.rs"]
mod doc_projection;
#[path = "projections/editor_buffer.rs"]
mod editor_buffer;
#[path = "projections/eval_session.rs"]
mod eval_session;
#[path = "projections/fmt_branch_comments.rs"]
mod fmt_branch_comments;
#[path = "projections/fmt_comments.rs"]
mod fmt_comments;
#[path = "projections/fmt_readable.rs"]
mod fmt_readable;
#[path = "projections/freestanding_object.rs"]
mod freestanding_object;
#[path = "projections/graph_batch.rs"]
mod graph_batch;
#[path = "projections/hygienic_gen.rs"]
mod hygienic_gen;
#[path = "projections/installed.rs"]
mod installed;
#[path = "projections/installed_diagnostics.rs"]
mod installed_diagnostics;
#[path = "support/installed_envelope.rs"]
mod installed_envelope;
#[path = "projections/installed_guidance.rs"]
mod installed_guidance;
#[path = "projections/language_server.rs"]
mod language_server;
#[path = "support/node_probe.rs"]
mod node_probe;
#[path = "projections/openapi_generation.rs"]
mod openapi_generation;
#[path = "support/plain_graph.rs"]
mod plain_graph;
#[path = "projections/plugin_manifest.rs"]
mod plugin_manifest;
#[path = "projections/portable_indexed_byte_data.rs"]
mod portable_indexed_byte_data;
#[path = "projections/projection_support.rs"]
mod projection_support;
#[path = "projections/protocol_projection.rs"]
mod protocol_projection;
#[path = "projections/public_api_descriptor.rs"]
mod public_api_descriptor;
#[path = "projections/public_generic_callable_boundary_ci_wiring.rs"]
mod public_generic_callable_boundary_ci_wiring;
#[path = "projections/public_generic_consumers.rs"]
mod public_generic_consumers;
#[path = "projections/public_generic_descriptor_carrier_hostile_replay.rs"]
mod public_generic_descriptor_carrier_hostile_replay;
#[path = "projections/public_generic_ownership_milestone.rs"]
mod public_generic_ownership_milestone;
#[path = "projections/query_projection.rs"]
mod query_projection;
#[path = "projections/region_report.rs"]
mod region_report;
#[path = "projections/related_locations.rs"]
mod related_locations;
#[path = "support/report.rs"]
mod report_support;
#[path = "projections/shapes_catalog.rs"]
mod shapes_catalog;
#[path = "projections/simd_report.rs"]
mod simd_report;
#[path = "projections/static_protocol_conformance.rs"]
mod static_protocol_conformance;
#[path = "support/temp_dir.rs"]
mod temp_dir;
#[path = "support/temp_source.rs"]
mod temp_source;
#[path = "projections/ui_schema.rs"]
mod ui_schema;
#[path = "projections/unsafe_boundaries.rs"]
mod unsafe_boundaries;
