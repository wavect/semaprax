//! Textual authority gates include every model-wait route under the same seam.

#[path = "authority_surface/continued_intent_sources.rs"]
mod continued_intent_sources;

#[test]
fn the_authorization_value_has_exactly_one_mint_site_in_the_crate() {
    let authorization_joined = [
        include_str!("../authorization.rs"),
        include_str!("../authorization/owned_wait_v8.rs"),
        include_str!("../authorization/owned_wait_v8/journal.rs"),
    ]
    .join("\n");
    let authorization = authorization_joined.as_str();
    let lifecycle = include_str!("../../agent_lifecycle.rs");
    let stages = include_str!("../stages.rs");
    let durable = include_str!("../durable.rs");
    let checkpoint = include_str!("../durable/checkpoint.rs");
    let journal = include_str!("../durable/journal.rs");
    let target_joined = [
        include_str!("../authorization/target_protocol/owned_wait_v8.rs"),
        include_str!("../authorization/target_protocol/owned_wait_v8/settlement.rs"),
        include_str!("../authorization/target_protocol/owned_wait_v8/physical.rs"),
    ]
    .join("\n");
    let model_wait_sources = [
        (
            "host_ownership/session_endpoint.rs",
            include_str!("../../host_ownership/session_endpoint.rs"),
        ),
        (
            "crates/semaprax-native-host/src/session_endpoint.rs",
            include_str!("../../../crates/semaprax-native-host/src/session_endpoint.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/carry/start.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/carry/start.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_effect/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_effect/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/continued_effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/continued_effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize/effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize/effect.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize/effect/prepared.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize/effect/prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect/prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect/prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize/effect/prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize/effect/prepared.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize/effect.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize/effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_authorize/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_authorize/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/continued_authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/continued_authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_model/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_model/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/continued_model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/continued_model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/resume.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/resume.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_prepared/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_prepared/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_start.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_start.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_start/checkpoint.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_start/checkpoint.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_start/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_start/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_start.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_start.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/continued_prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/continued_prepared.rs"),
        ),

        (
            "interpreter/resumable/owned_frame/registered_stage/observe/failed_cleanup.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/observe/failed_cleanup.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/observe/failed_cleanup.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/observe/failed_cleanup.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/failed_cleanup.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/failed_cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/failed_observe_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/failed_observe_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/observe_settlement/failed_cleanup.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/observe_settlement/failed_cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/failed_observe_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/failed_observe_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/failed_observe_funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/failed_observe_funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/failed_observe_cleanup.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/failed_observe_cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/capacity/reduce.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/capacity/reduce.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/reduce.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/reduce.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/wait.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/wait.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/model.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/model.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/effect/live_append.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/intent.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/intent.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/intent.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/intent.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/activation.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/activation.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/intent/dispatch.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/intent/dispatch.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement.rs"
            ),
        ),
        (
            "agent_lifecycle/authorization/target_protocol/owned_wait_v8/settlement/accounting.rs",
            include_str!(
                "../../agent_lifecycle/authorization/target_protocol/owned_wait_v8/settlement/accounting.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/inventory/accounting.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/inventory/accounting.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/authorize.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/authorize.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/resume.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/live_run/resume.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/authorize.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/live_run/authorize.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/authorize/effect_failed_state.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/authorize/effect_failed_state.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup/failed_state.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/observe_settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/observe_settlement.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/settlement.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/observe_settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/observe_settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/observe_settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/observe_settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/observer.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/observer.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/observer_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/observer_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/observer_failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/observer_failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/observer_failed_state/state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/observer_failed_state/state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/carry.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/carry.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/cumulative.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/cumulative.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/capacity/cumulative.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/capacity/cumulative.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/inventory/cumulative.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/inventory/cumulative.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce/step/continue.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce/step/continue.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/authorize/observer_failed_state.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/authorize/observer_failed_state.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup/observer_failed_state.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup/observer_failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/observer_terminal.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/observer_terminal.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/observer_failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/observer_failed_state.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/live_append.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/live_append.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce/step.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce/step.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/live_stage.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/live_stage.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce.rs"),
        ),
        (
            "provider_adapter_sdk/progress.rs",
            include_str!("../../provider_adapter_sdk/progress.rs"),
        ),
        (
            "provider_adapter_sdk/source_bridge/dispatch.rs",
            include_str!("../../provider_adapter_sdk/source_bridge/dispatch.rs"),
        ),
        (
            "provider_adapter_sdk/source_bridge/owned_wait_v8.rs",
            include_str!("../../provider_adapter_sdk/source_bridge/owned_wait_v8.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/reduce_fold.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/reduce_fold.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/reduce_inventory.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/reduce_inventory.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/reduce_model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/reduce_model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/reduce_wire.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/reduce_wire.rs"),
        ),
        (
            "resumable_effects/owned_frame/v2/reduce_wire.rs",
            include_str!("../../resumable_effects/owned_frame/v2/reduce_wire.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/capacity/effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/capacity/effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/effect_fold.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/effect_fold.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/ready_commitment.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/ready_commitment.rs"),
        ),
        (
            "authorization/owned_wait_v8/journal.rs",
            include_str!("../authorization/owned_wait_v8/journal.rs"),
        ),
        (
            "iterative/effects/live/owned_wait_v8.rs",
            include_str!("../iterative/effects/live/owned_wait_v8.rs"),
        ),
        (
            "authorization/target_protocol/owned_wait_v8.rs",
            target_joined.as_str(),
        ),
        (
            "iterative/effects/live/model_wait.rs",
            include_str!("../iterative/effects/live/model_wait.rs"),
        ),
        (
            "iterative/source_live/model_wait.rs",
            include_str!("../iterative/source_live/model_wait.rs"),
        ),
        (
            "iterative/source_live/session/model_wait.rs",
            include_str!("../iterative/source_live/session/model_wait.rs"),
        ),
        (
            "iterative/model_wait.rs",
            include_str!("../iterative/model_wait.rs"),
        ),
        (
            "execution_revision/typed_durable/model_wait.rs",
            include_str!("../../execution_revision/typed_durable/model_wait.rs"),
        ),
    ];

    // The struct literal that builds the value exists exactly once, and its
    // fields are private to the authorization module, so no other module can
    // name them even inside this crate.
    assert_eq!(authorization.matches("\n    Authorized {").count(), 1);
    assert_eq!(lifecycle.matches("Authorized {").count(), 0);
    assert_eq!(stages.matches("Authorized {").count(), 0);
    // The durable path adds no second route: it never names the struct, never
    // names the mint, and reaches an authorization only by running the same
    // validated authorizing transition once.
    for (name, source) in [
        ("durable.rs", durable),
        ("durable/checkpoint.rs", checkpoint),
        ("durable/journal.rs", journal),
    ]
    .into_iter()
    .chain(model_wait_sources)
    .chain(continued_intent_sources::SOURCES.iter().copied())
    {
        assert_eq!(source.matches("Authorized {").count(), 0, "{name}");
        assert_eq!(source.matches("mint(").count(), 0, "{name}");
    }
    assert_eq!(durable.matches("run_authorize_stage(").count(), 1);
    assert!(authorization.contains("pub struct Authorized {\n    binding: String,"));

    // The mint is private and is called exactly once, from the function that
    // runs the validated authorizing transition.
    assert!(authorization.contains("\nfn mint("));
    assert!(!authorization.contains("pub fn mint("));
    assert!(!authorization.contains("pub(super) fn mint("));
    assert!(!authorization.contains("pub(crate) fn mint("));
    assert_eq!(
        authorization.matches("mint(binding, budget, seal)").count(),
        1
    );
    let (_, after) = authorization
        .split_once("pub(super) fn run_authorize_stage(")
        .expect("the mint's only caller is the authorize-stage runner");
    assert!(after.contains("mint(binding, budget, seal)"));

    // The value derives nothing: it is not `Clone`, not `Copy`, and has no
    // `Default`, so one grant admits at most one effect.
    // Audit the authorization carriers, not the copyable backend selector.
    let carriers = authorization
        .split_once("/// The single mint site")
        .unwrap()
        .0;
    assert!(!carriers.contains("#[derive"));
    assert!(!authorization.contains("impl Clone for Authorized"));
    assert!(!authorization.contains("impl Default for Authorized"));

    // Nothing in the lifecycle reaches a host, a process or the environment.
    for forbidden in [
        "std::net::",
        "std::env::",
        "TcpStream",
        "Command::new",
        "fs::write",
        "fs::read",
        "File::create",
    ] {
        for (name, source) in [
            ("authorization.rs", authorization),
            ("agent_lifecycle.rs", lifecycle),
            ("stages.rs", stages),
            ("durable.rs", durable),
            ("durable/checkpoint.rs", checkpoint),
            ("durable/journal.rs", journal),
        ]
        .into_iter()
        .chain(model_wait_sources)
        .chain(continued_intent_sources::SOURCES.iter().copied())
        {
            assert!(!source.contains(forbidden), "{name} contains {forbidden}");
        }
    }
}

#[test]
fn the_stage_executor_seam_has_exactly_three_implementations_and_one_dispatch_route() {
    let authorization_joined = [
        include_str!("../authorization.rs"),
        include_str!("../authorization/owned_wait_v8.rs"),
        include_str!("../authorization/owned_wait_v8/journal.rs"),
    ]
    .join("\n");
    let authorization = authorization_joined.as_str();
    let native_executor = include_str!("../authorization/native_executor.rs");
    let wasm_executor = include_str!("../authorization/wasm_executor.rs");
    let lifecycle = include_str!("../../agent_lifecycle.rs");
    let stages = include_str!("../stages.rs");
    let durable = include_str!("../durable.rs");
    let checkpoint = include_str!("../durable/checkpoint.rs");
    let journal = include_str!("../durable/journal.rs");
    let target_joined = [
        include_str!("../authorization/target_protocol/owned_wait_v8.rs"),
        include_str!("../authorization/target_protocol/owned_wait_v8/settlement.rs"),
        include_str!("../authorization/target_protocol/owned_wait_v8/physical.rs"),
    ]
    .join("\n");
    let model_wait_sources = [
        (
            "host_ownership/session_endpoint.rs",
            include_str!("../../host_ownership/session_endpoint.rs"),
        ),
        (
            "crates/semaprax-native-host/src/session_endpoint.rs",
            include_str!("../../../crates/semaprax-native-host/src/session_endpoint.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/carry/start.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/carry/start.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_effect/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_effect/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/continued_effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/continued_effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize/effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize/effect.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize/effect/prepared.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize/effect/prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect/prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect/prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize/effect/prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize/effect/prepared.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize/effect.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize/effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_authorize/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_authorize/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/continued_authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/continued_authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model/authorize.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/wait/continued/model/authorize.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_model/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_model/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/continued_model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/continued_model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/resume.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared/model/resume.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start/model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_prepared/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_prepared/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_start.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_start.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_start/checkpoint.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_start/checkpoint.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/continued_start/funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/continued_start/funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/start.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry/start/prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_prepared.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_start.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/turn_start.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/continued_prepared.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/continued_prepared.rs"),
        ),

        (
            "interpreter/resumable/owned_frame/registered_stage/observe/failed_cleanup.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/observe/failed_cleanup.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/observe/failed_cleanup.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/live_run/observe/failed_cleanup.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/failed_cleanup.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/failed_cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/failed_observe_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/failed_observe_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/observe_settlement/failed_cleanup.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/observe_settlement/failed_cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/candidate/failed_observe_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/candidate/failed_observe_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/failed_observe_funnel.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/failed_observe_funnel.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/failed_observe_cleanup.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/failed_observe_cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/capacity/reduce.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/capacity/reduce.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/reduce.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/reduce.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/wait.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/wait.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/model.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/model.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/effect/live_append.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/intent.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/intent.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/intent.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/intent.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/activation.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/activation.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/intent/dispatch.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/intent/dispatch.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement.rs"
            ),
        ),
        (
            "agent_lifecycle/authorization/target_protocol/owned_wait_v8/settlement/accounting.rs",
            include_str!(
                "../../agent_lifecycle/authorization/target_protocol/owned_wait_v8/settlement/accounting.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/inventory/accounting.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/inventory/accounting.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/append/owned_effect.rs"
            ),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/authorize.rs",
            include_str!(
                "../../live_invocation/source_journal/owned_wait_v8/live_upstream/authorize.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/resume.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/live_run/resume.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/live_run/authorize.rs",
            include_str!(
                "../../interpreter/resumable/owned_frame/registered_stage/live_run/authorize.rs"
            ),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/authorize/effect_failed_state.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/authorize/effect_failed_state.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup/failed_state.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/observe_settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/observe_settlement.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/settlement.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/observe_settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/observe_settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue/settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/observe_settlement.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/consumed/reduce_hold/observe_settlement.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/observer.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/observer.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/observer_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/observer_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/observer_failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/observer_failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/observer_failed_state/state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/observer_failed_state/state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/observe/settlement/carry.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/carry.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append/carry.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/fold/cumulative.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/fold/cumulative.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/capacity/cumulative.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/capacity/cumulative.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/inventory/cumulative.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/inventory/cumulative.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/continue_observe/live_append.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce/step/continue.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce/step/continue.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step/continue.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/authorize/observer_failed_state.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/authorize/observer_failed_state.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup/observer_failed_state.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup/observer_failed_state.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/observer_terminal.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/observer_terminal.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/observer_failed_state.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/observer_failed_state.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/live_append.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/physical_step/live_append.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce/step.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce/step.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce/step.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/reduce/live_stage.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/reduce/live_stage.rs"),
        ),
        (
            "interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup.rs",
            include_str!("../../interpreter/resumable/owned_frame/registered_stage/effect/live_append/settlement/cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/live_upstream/effect/authorization/prepared/intent/dispatch/settlement/cleanup/reduce.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/append/owned_effect/settlement/cleanup/reduce.rs"),
        ),
        (
            "provider_adapter_sdk/progress.rs",
            include_str!("../../provider_adapter_sdk/progress.rs"),
        ),
        (
            "provider_adapter_sdk/source_bridge/dispatch.rs",
            include_str!("../../provider_adapter_sdk/source_bridge/dispatch.rs"),
        ),
        (
            "provider_adapter_sdk/source_bridge/owned_wait_v8.rs",
            include_str!("../../provider_adapter_sdk/source_bridge/owned_wait_v8.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/reduce_fold.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/reduce_fold.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/reduce_inventory.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/reduce_inventory.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/reduce_model.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/reduce_model.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/reduce_wire.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/reduce_wire.rs"),
        ),
        (
            "resumable_effects/owned_frame/v2/reduce_wire.rs",
            include_str!("../../resumable_effects/owned_frame/v2/reduce_wire.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/capacity/effect.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/capacity/effect.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/effect_fold.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/effect_fold.rs"),
        ),
        (
            "live_invocation/source_journal/owned_wait_v8/ready_commitment.rs",
            include_str!("../../live_invocation/source_journal/owned_wait_v8/ready_commitment.rs"),
        ),
        (
            "authorization/owned_wait_v8/journal.rs",
            include_str!("../authorization/owned_wait_v8/journal.rs"),
        ),
        (
            "iterative/effects/live/owned_wait_v8.rs",
            include_str!("../iterative/effects/live/owned_wait_v8.rs"),
        ),
        (
            "authorization/target_protocol/owned_wait_v8.rs",
            target_joined.as_str(),
        ),
        (
            "iterative/effects/live/model_wait.rs",
            include_str!("../iterative/effects/live/model_wait.rs"),
        ),
        (
            "iterative/source_live/model_wait.rs",
            include_str!("../iterative/source_live/model_wait.rs"),
        ),
        (
            "iterative/source_live/session/model_wait.rs",
            include_str!("../iterative/source_live/session/model_wait.rs"),
        ),
        (
            "iterative/model_wait.rs",
            include_str!("../iterative/model_wait.rs"),
        ),
        (
            "execution_revision/typed_durable/model_wait.rs",
            include_str!("../../execution_revision/typed_durable/model_wait.rs"),
        ),
    ];
    let rich_stage = include_str!("../rich_stage.rs");
    let driver = include_str!("../iterative/driver.rs");
    let live_joined = [
        include_str!("../iterative/driver/live.rs"),
        include_str!("../iterative/driver/live/kernel.rs"),
        include_str!("../iterative/driver/live/retained.rs"),
    ]
    .join("\n");
    let live = live_joined.as_str();
    let target_live_joined = [
        include_str!("../iterative/effects/live.rs"),
        include_str!("../iterative/effects/live/owned_wait_v8.rs"),
    ]
    .join("\n");
    let target_live = target_live_joined.as_str();
    let target_metered = include_str!("../iterative/effects/metered.rs");

    // `StageExecutor` is implemented exactly three times in the whole tree:
    // the interpreter-backed executor here in `authorization.rs`, the
    // native C11 executor (#142) in `authorization/native_executor.rs`, and
    // the Core Wasm executor (#143) in `authorization/wasm_executor.rs`.
    // Extending this count from one to three is the deliberate, reviewed
    // outcome of admitting those two backends -- not a regression of the
    // seal. `sealed::Sealed`, defined once in a private `mod sealed` nested
    // in `authorization.rs`, is visible only to `authorization.rs` and the
    // two submodules it declares, so nothing outside this module's own tree
    // could add a fourth implementation even if it tried; the compiler, not
    // this scan, is what actually enforces that (see the `compile_fail`
    // doctest on `StageExecutor` itself).
    assert_eq!(authorization.matches("impl StageExecutor for").count(), 1);
    assert_eq!(native_executor.matches("impl StageExecutor for").count(), 1);
    assert_eq!(wasm_executor.matches("impl StageExecutor for").count(), 1);
    assert_eq!(authorization.matches("mod sealed").count(), 1);
    for (name, source) in [
        ("agent_lifecycle.rs", lifecycle),
        ("stages.rs", stages),
        ("durable.rs", durable),
        ("durable/checkpoint.rs", checkpoint),
        ("durable/journal.rs", journal),
        ("rich_stage.rs", rich_stage),
        ("iterative/driver.rs", driver),
        ("iterative/driver/live.rs", live),
        ("iterative/effects/live.rs", target_live),
        ("iterative/effects/metered.rs", target_metered),
    ]
    .into_iter()
    .chain(model_wait_sources)
    .chain(continued_intent_sources::SOURCES.iter().copied())
    {
        assert_eq!(
            source.matches("impl StageExecutor for").count(),
            0,
            "{name}"
        );
        assert_eq!(source.matches("mod sealed").count(), 0, "{name}");
    }
    for (name, source) in [
        ("authorization/native_executor.rs", native_executor),
        ("authorization/wasm_executor.rs", wasm_executor),
    ] {
        assert_eq!(source.matches("mod sealed").count(), 0, "{name}");
    }

    // Every stage dispatch this crate's `src/agent_lifecycle/**` file lease
    // can reach now calls the sealed `dispatch`/`dispatch_on` instead of
    // `evaluate_retained_call` directly. The Rich Proposal binder used to
    // call it twice (authorize and reduce); it now calls it zero times. The
    // native and Wasm executors never call it at all -- they compile and
    // run the stage body through their own backend instead.
    assert_eq!(authorization.matches("evaluate_retained_call(").count(), 1);
    for (name, source) in [
        ("rich_stage.rs", rich_stage),
        ("durable.rs", durable),
        ("iterative/driver.rs", driver),
        ("iterative/driver/live.rs", live),
        ("iterative/effects/live.rs", target_live),
        ("iterative/effects/metered.rs", target_metered),
        ("stages.rs", stages),
        ("authorization/native_executor.rs", native_executor),
        ("authorization/wasm_executor.rs", wasm_executor),
    ]
    .into_iter()
    .chain(model_wait_sources)
    .chain(continued_intent_sources::SOURCES.iter().copied())
    {
        assert_eq!(
            source.matches("evaluate_retained_call(").count(),
            0,
            "{name}"
        );
    }

    // The module-root `CompiledAgentLifecycle::evaluate` was the last
    // bypass: it called `evaluate_retained_call` directly, outside the
    // seam. It now routes through `authorization::dispatch` like every
    // other stage execution, so the count here is zero. If it ever becomes
    // non-zero again a second, unsealed execution route has reappeared.
    assert_eq!(lifecycle.matches("evaluate_retained_call(").count(), 0);
}
