//! One authenticated acquisition for the scalar link and the joined link.
//!
//! A command that accepts both reads, authenticates and replays its inputs
//! once. A refusal of the scalar profile hands the same held files and the
//! sources verified from them to the joined linker. Nothing outlives the
//! invocation, and every input is rechecked before the joined link starts.

use std::path::Path;
use std::sync::Arc;

use super::{joinable, operate, Inputs, ProjectProgram, Refusal};
use crate::diagnostic::Diagnostic;
use crate::project::{
    build, snapshot_building, source_hint, standard_dependencies, with_snapshot_operation,
    ProjectHostAccess, ProjectProfile, ProjectRevision, ProjectSnapshot,
};
use crate::semantic_workspace::SemanticWorkspaceSource;

enum Scalar {
    Linked(Arc<ProjectRevision>),
    Refused(Refusal),
}

/// Run `scalar` on the ordinary link. Where the link or `scalar` gives only
/// refusals of the scalar profile, run `joined` on the same held inputs.
/// `refuse` combines the scalar refusal with that of the joined route.
pub(super) fn with_linked<T>(
    manifest_path: &Path,
    scalar: impl FnOnce(&mut ProjectSnapshot) -> Result<T, Refusal>,
    joined: impl FnOnce(&mut ProjectSnapshot<Inputs>, ProjectProgram) -> Result<T, Refusal>,
    refuse: impl FnOnce(Refusal, Refusal) -> Refusal,
) -> Result<T, Refusal> {
    // The loader rechecks every held input after the scalar link, also when
    // that link refused.
    let (snapshot, (linked, inputs)) = acquire(manifest_path)?;
    let (held, errors) = match linked {
        Scalar::Refused(errors) => (snapshot, errors),
        Scalar::Linked(revision) => {
            let mut held = rebind(snapshot, revision);
            match scalar(&mut held) {
                Err(mut errors) if inputs.is_some() && ProjectProgram::may_follow(&errors) => {
                    if let Err(mut drift) = held.recheck() {
                        errors.append(&mut drift);
                        return Err(errors);
                    }
                    // This releases the scalar revision before the joined link.
                    (rebind(held, Arc::new(())), errors)
                }
                result => return with_snapshot_operation(held, |_| result),
            }
        }
    };
    let Some(mut inputs) = inputs else {
        return Err(errors);
    };
    standard_dependencies::extend_sources(&inputs.manifest, &mut inputs.sources)
        .and_then(|()| operate(rebind(held, Arc::new(inputs)), joined))
        .map_err(|cause| refuse(errors, cause))
}

type Acquired = (ProjectSnapshot<()>, (Scalar, Option<Inputs>));

fn acquire(manifest_path: &Path) -> Result<Acquired, Refusal> {
    let (snapshot, (mut scalar, inputs)) = snapshot_building::load_snapshot_building_with_controls(
        manifest_path,
        ProjectHostAccess::Generic,
        |manifest, sources, _| {
            if manifest.project_profile() == ProjectProfile::SourceLocalFutureIndexedRustV1 {
                return Err(vec![Diagnostic::io(
                        "SPX-H006",
                        "source-local-future-indexed-rust.v1 requires authenticated indexed Rust selections",
                    )]);
            }
            // The scalar build consumes its sources. This copy is bounded by
            // the Project source limit and replaces a second acquisition.
            let inputs = joinable(&manifest).then(|| Inputs {
                manifest: manifest.clone(),
                sources: sources
                    .iter()
                    .map(|source| SemanticWorkspaceSource {
                        path: source.path.clone(),
                        source: source.source.clone(),
                    })
                    .collect(),
            });
            let scalar = match build::build_owned(&manifest, sources) {
                Ok(built) => Scalar::Linked(Arc::new(ProjectRevision::from_built(manifest, built))),
                Err(errors) if inputs.is_some() && ProjectProgram::may_follow(&errors) => {
                    Scalar::Refused(errors)
                }
                Err(errors) => return Err(errors),
            };
            Ok::<_, Refusal>((Arc::new(()), (scalar, inputs)))
        },
    )?;
    // The loader adds these hints only to a build that it sees fail.
    if let (Scalar::Refused(errors), Some(inputs)) = (&mut scalar, &inputs) {
        let declared = inputs.manifest.sources();
        let hinted =
            source_hint::hint_unlisted_module(std::mem::take(errors), &snapshot.root, declared);
        *errors = source_hint::hint_importable_function(hinted, &snapshot.root, declared);
    }
    Ok((snapshot, (scalar, inputs)))
}

/// Move every held object to another view of the same inputs.
fn rebind<A, B>(held: ProjectSnapshot<A>, revision: Arc<B>) -> ProjectSnapshot<B> {
    let ProjectSnapshot {
        root,
        revision: _,
        host_policy,
        declared_inputs,
        held_manifest,
        held_sources,
        held_dependency_sources,
        held_test_dependency_sources,
        installed,
        held_directories,
        published_subject,
        request_invalidation,
    } = held;
    ProjectSnapshot {
        root,
        revision,
        host_policy,
        declared_inputs,
        held_manifest,
        held_sources,
        held_dependency_sources,
        held_test_dependency_sources,
        installed,
        held_directories,
        published_subject,
        request_invalidation,
    }
}
