//! Actions: steps applied one after another to a text before it is pasted.
//! A step is a built-in transformation or a script of the user.

use clipit_core::{Error, Result, Step};
use clipit_storage::Store;

use crate::scripts::{self, Limits};

/// Runs the steps over a text. The scripts are taken from the library by
/// number, so an action keeps working when a script is edited.
pub fn apply(store: &Store, text: &str, steps: &[Step]) -> Result<String> {
    let mut current = text.to_owned();
    for step in steps {
        current = match step {
            Step::Transform(transform) => transform.apply(&current)?,
            Step::Script { script } => {
                let script = store
                    .script(*script)?
                    .ok_or_else(|| Error::new("scriptMissing").with("id", script))?;
                scripts::run(&script.source, &current, Limits::default())
                    .map_err(|error| error.with("name", &script.name))?
            }
        };
    }
    Ok(current)
}

/// Runs a script that is not in the library yet, as the editor does to
/// show what it gives.
pub fn try_script(source: &str, input: &str) -> Result<String> {
    scripts::run(source, input, Limits::default())
}

/// Runs the action with this number over a text.
pub fn run(store: &Store, action: i64, text: &str) -> Result<String> {
    let action = store
        .action(action)?
        .ok_or_else(|| Error::new("notFound").with("id", action))?;
    apply(store, text, &action.steps)
}

#[cfg(test)]
mod tests {
    use clipit_core::Transform;

    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(
            &folder.path().join("history.db"),
            &folder.path().join("blobs"),
        )
        .unwrap();
        (folder, store)
    }

    #[test]
    fn steps_run_in_order_through_transformations_and_scripts() {
        let (_folder, store) = store();
        let script = store
            .save_script(None, "Reverse", "return text:reverse()", 1)
            .unwrap();
        let steps = [
            Step::Transform(Transform::Trim),
            Step::Script { script: script.id },
            Step::Transform(Transform::Upper),
        ];
        assert_eq!(apply(&store, "  abc ", &steps).unwrap(), "CBA");

        let action = store.save_action(None, "Shout back", &steps, 2).unwrap();
        assert_eq!(run(&store, action.id, " xy").unwrap(), "YX");
        assert_eq!(
            run(&store, action.id + 1, "x").unwrap_err().code,
            "notFound"
        );
    }

    #[test]
    fn an_edited_script_changes_what_the_action_gives() {
        let (_folder, store) = store();
        let script = store
            .save_script(None, "Mark", "return text .. '!'", 1)
            .unwrap();
        let steps = [Step::Script { script: script.id }];
        assert_eq!(apply(&store, "a", &steps).unwrap(), "a!");
        store
            .save_script(Some(script.id), "Mark", "return text .. '?'", 2)
            .unwrap();
        assert_eq!(apply(&store, "a", &steps).unwrap(), "a?");
    }

    #[test]
    fn a_failing_step_stops_the_action_and_names_the_script() {
        let (_folder, store) = store();
        let script = store
            .save_script(None, "Broken", "error('no luck')", 1)
            .unwrap();
        let error = apply(
            &store,
            "a",
            &[
                Step::Script { script: script.id },
                Step::Transform(Transform::Upper),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code, "scriptError");
        assert!(error.to_string().contains("Broken"), "{error}");

        let missing = apply(&store, "a", &[Step::Script { script: 999 }]).unwrap_err();
        assert_eq!(missing.code, "scriptMissing");
        assert_eq!(
            apply(&store, "{", &[Step::Transform(Transform::JsonPretty)])
                .unwrap_err()
                .code,
            "badJson"
        );
    }

    #[test]
    fn a_script_is_tried_before_it_is_kept() {
        assert_eq!(try_script("return text:upper()", "a").unwrap(), "A");
        assert_eq!(
            try_script("return 1 +", "a").unwrap_err().code,
            "scriptError"
        );
    }
}
