#![forbid(unsafe_code)]

#[path = "../teamdesk_web.rs"]
mod web;

use web::{
    client::Computed,
    enums::{Priority, TaskStatus},
    task,
};

fn main() -> Result<(), web::client::Error> {
    let mut fields = task::Fields {
        project_id: 1,
        milestone_id: 2,
        sprint_id: 3,
        member_id: 4,
        title: "Verify references".into(),
        details: String::new(),
        priority: Priority::High,
        status: TaskStatus::Todo,
        estimate: 5,
        spent: 2,
    };
    let create = task::create(&fields)?;
    let wire = std::str::from_utf8(create.body().unwrap()).unwrap();
    let row = format!(
        r#"{{"id":5,"remaining":3,"overrun":false,"weight":15,"open":true,{}"#,
        &wire[1..]
    );
    let result = create.decode(201, row.as_bytes())?;
    assert_eq!(result.open, Computed::Value(true));
    assert_eq!(result.remaining, Computed::Value(3));
    assert_eq!(result.project_id, 1);
    let broken = row.replace(r#""project_id":1"#, r#""project_id":0"#);
    assert!(create.decode(201, broken.as_bytes()).is_err());
    fields.project_id = 0;
    assert!(task::create(&fields).is_err());
    Ok(())
}
