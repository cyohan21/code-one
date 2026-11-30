//! Human-only read of the exact saved revision named by a pending edit proposal.
use super::{Host, Mode, Proposal, Result, e, policy};
use crate::projects;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
impl Host {
    pub fn preview_edit(
        &self,
        db: &Connection,
        task: &str,
        review: &str,
        native: bool,
    ) -> Result<Value> {
        let record=db.query_row(
            "SELECT mode,project,root,identity,proposal FROM tool_review WHERE id=?1 AND task=?2 AND state='pending' AND created>unixepoch()-900",
            params![review,task],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?))
        ).optional().map_err(e)?.ok_or("This review is no longer pending")?;
        let (mode, project, root, identity, raw) = record;
        let current = self.authorized_mode(db, task)?;
        if current.value() != mode
            || (current == Mode::BuildUnrestricted && !native)
            || projects::bound_project(db, task)?.as_deref() != Some(&project)
        {
            return Err("The project or mode changed. Request a fresh review.".into());
        }
        let proposal: Proposal = serde_json::from_str(&raw).map_err(e)?;
        proposal.validate(current)?;
        let Proposal::EditFile {
            root: index,
            path,
            expected_revision,
            content,
        } = proposal
        else {
            return Err("Choose a pending file edit".into());
        };
        let grant = policy::grant(db, &project, index)?;
        if grant.path.to_str() != Some(&root) || grant.identity != identity {
            return Err("The folder grant changed".into());
        }
        let base = grant
            .workspace
            .read_bounded(0, &path, policy::MAX_CONTENT as u64)
            .map_err(e)?;
        if base.revision != expected_revision {
            return Err("File changed since the proposal. Request a new edit to review.".into());
        }
        Ok(
            json!({"task":task,"action":"tools.preview","id":review,"before":base.text,"after":content}),
        )
    }
}
