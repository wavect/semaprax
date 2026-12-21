//! Measure authenticated Project execution without raising the default fuel limit.
use semaprax::project::{self, ProjectExecutionOptions, ProjectExecutionOutcome};
use std::path::Path;

fn main() {
    let used = project::with_authenticated_project(Path::new("app/semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let options = ProjectExecutionOptions::default();
        assert_eq!(options.max_steps, 1_000_000);
        let result = snapshot.execute_entry(&options)?;
        assert_eq!(result.outcome(), &ProjectExecutionOutcome::Returned(0));
        Ok(result.steps_used())
    })
    .expect("checked case group");
    println!("{used}");
}
