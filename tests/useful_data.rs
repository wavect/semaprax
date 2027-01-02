//! The useful-data product surface: whole example projects carried end to end
//! through the interpreter, the native backend, Wasm and the command lanes,
//! together with the bounded command-I/O and transcript contracts they rely on.
//!
//! One harness binary for the product-surface subject. Each module below was its
//! own integration test binary and every one statically linked the whole
//! compiler, so the family cost fourteen executables to express one subject. The
//! modules stay independent: each uses a private fixture root for generated
//! artifacts and asserts only over its own project.
//!
//! `mod` in a test crate root resolves against `tests/`, so each module names
//! its file explicitly.

#[path = "support/backend_tools.rs"]
mod backend_tools;
#[path = "support/native_names.rs"]
mod native_names;
#[path = "support/native_probe.rs"]
mod native_probe;
#[path = "support/piped_command.rs"]
mod piped_command;
#[path = "support/refused_connection.rs"]
mod refused_connection;
#[path = "support/temp_dir.rs"]
mod temp_dir;
#[path = "support/temp_source.rs"]
mod temp_source;

#[path = "useful_data/agent_response_project.rs"]
mod agent_response_project;
#[path = "useful_data/aggregate_contract_failure_lanes.rs"]
mod aggregate_contract_failure_lanes;
#[path = "useful_data/arrays_bytes_frontend.rs"]
mod arrays_bytes_frontend;
#[path = "useful_data/backend.rs"]
mod backend;
#[path = "useful_data/bounded_language_command_io.rs"]
mod bounded_language_command_io;
#[path = "useful_data/bounded_language_network_io.rs"]
mod bounded_language_network_io;
#[path = "useful_data/bounded_stdout_transcript.rs"]
mod bounded_stdout_transcript;
#[path = "useful_data/byte_outcome_helpers.rs"]
mod byte_outcome_helpers;
#[path = "useful_data/byte_slice_for_runtime.rs"]
mod byte_slice_for_runtime;
#[path = "useful_data/call_depth_site.rs"]
mod call_depth_site;
#[path = "useful_data/call_limits.rs"]
mod call_limits;
#[path = "useful_data/catalog_normalizer_application.rs"]
mod catalog_normalizer_application;
#[path = "useful_data/catalog_normalizer_oracle.rs"]
mod catalog_normalizer_oracle;
#[path = "useful_data/command_flow/mod.rs"]
mod command_flow;
#[path = "useful_data/command_frames.rs"]
mod command_frames;
#[path = "useful_data/command_policy_cli.rs"]
mod command_policy_cli;
#[path = "useful_data/command_policy_clock.rs"]
mod command_policy_clock;
#[path = "useful_data/command_policy_compiled_files.rs"]
mod command_policy_compiled_files;
#[path = "useful_data/command_policy_files.rs"]
mod command_policy_files;
#[path = "useful_data/command_policy_replay.rs"]
mod command_policy_replay;
#[cfg(unix)]
#[path = "useful_data/command_policy_scratch.rs"]
mod command_policy_scratch;
#[path = "useful_data/command_policy_updates.rs"]
mod command_policy_updates;
#[path = "useful_data/command_v1.rs"]
mod command_v1;
#[path = "useful_data/command_v2.rs"]
mod command_v2;
#[path = "useful_data/config_validator_project.rs"]
mod config_validator_project;
#[path = "useful_data/durable_job_writer.rs"]
mod durable_job_writer;
#[path = "useful_data/environment_io.rs"]
mod environment_io;
#[path = "useful_data/filesystem_interpreter.rs"]
mod filesystem_interpreter;
#[cfg(unix)]
#[path = "useful_data/filesystem_io_native.rs"]
mod filesystem_io_native;
#[path = "useful_data/filesystem_ops_wasm.rs"]
mod filesystem_ops_wasm;
#[cfg(unix)]
#[path = "useful_data/filesystem_v2_native.rs"]
mod filesystem_v2_native;
#[path = "useful_data/filesystem_v2_wasm.rs"]
mod filesystem_v2_wasm;
#[path = "useful_data/host_command_operations.rs"]
mod host_command_operations;
#[path = "useful_data/hosted_retention.rs"]
mod hosted_retention;
#[path = "useful_data/https_session_source.rs"]
mod https_session_source;
#[path = "useful_data/interpreter.rs"]
mod interpreter;
#[path = "useful_data/job_service_project.rs"]
mod job_service_project;
#[path = "useful_data/language_command_io_native.rs"]
mod language_command_io_native;
#[path = "useful_data/line_command_io_native.rs"]
mod line_command_io_native;
#[path = "useful_data/line_filter_project_v7.rs"]
mod line_filter_project_v7;
#[path = "useful_data/long_texts.rs"]
mod long_texts;
#[path = "useful_data/long_writes.rs"]
mod long_writes;
#[path = "useful_data/native.rs"]
mod native;
#[path = "useful_data/network_chunk_consumption.rs"]
mod network_chunk_consumption;
#[path = "useful_data/network_http_handler.rs"]
mod network_http_handler;
#[path = "useful_data/network_io_interpreter.rs"]
mod network_io_interpreter;
#[cfg(unix)]
#[path = "useful_data/network_io_native.rs"]
mod network_io_native;
#[path = "useful_data/network_io_wasm.rs"]
mod network_io_wasm;
#[path = "useful_data/process_io.rs"]
mod process_io;
#[path = "useful_data/project.rs"]
mod project;
#[path = "useful_data/runtime_limits.rs"]
mod runtime_limits;
#[path = "useful_data/task_service_logging_policy.rs"]
mod task_service_logging_policy;
#[path = "useful_data/task_service_project.rs"]
mod task_service_project;
#[path = "useful_data/text_memory.rs"]
mod text_memory;
#[path = "useful_data/vector_stats_project.rs"]
mod vector_stats_project;
#[path = "useful_data/wasm.rs"]
mod wasm;

#[path = "useful_data/websocket_authority.rs"]
mod websocket_authority;

#[path = "support/tls_loopback.rs"]
mod tls_loopback;

#[path = "useful_data/https_body.rs"]
mod https_body;
#[path = "useful_data/sse_transport.rs"]
mod sse_transport;
#[path = "useful_data/terminal_app.rs"]
mod terminal_app;
#[path = "useful_data/terminal_events.rs"]
mod terminal_events;
#[path = "useful_data/terminal_sessions.rs"]
mod terminal_sessions;
#[path = "useful_data/websocket_transport.rs"]
mod websocket_transport;
