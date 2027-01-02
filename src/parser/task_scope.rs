//! `tasks { let a = f(x); let b = g(a); join b }`: a bounded lexical scope of
//! named calls. It is an ordinary block whose statements carry
//! `LetSyntax::Task`; its edges are the task names among the arguments. The
//! verifier resolves the names and checks the signatures.
use super::*;
use crate::ast::LetSyntax;

const MAX_TASKS: usize = 32;
const MAX_ARGUMENTS: usize = 8;
const SHAPE: &str = "write `tasks { let a = f(x); let b = g(a); join b }`";

struct Task {
    name: String,
    name_span: Span,
    call: Expr,
    span: Span,
}

impl Task {
    /// The names this task reads, in argument order. A field path reads its
    /// base variable; the span covers the whole argument.
    fn reads(&self) -> impl Iterator<Item = (&str, Span)> {
        let args = match &self.call.kind {
            ExprKind::Call { args, .. } => args.as_slice(),
            _ => &[],
        };
        args.iter().filter_map(|arg| {
            let mut root = arg;
            while let ExprKind::Project { base, .. } = &root.kind {
                root = base;
            }
            match &root.kind {
                ExprKind::Var(name) => Some((name.as_str(), arg.span)),
                _ => None,
            }
        })
    }
}

impl Parser {
    /// Whether the word `tasks` before the cursor opens a scope. The fields of
    /// a record of that name may still be called `let` and `join`.
    pub(super) fn at_task_scope(&self) -> bool {
        let kind = |offset: usize| self.tokens.get(self.cursor + offset).map(|t| &t.kind);
        kind(0) == Some(&TokenKind::LBrace)
            && matches!(kind(1), Some(TokenKind::Ident(word)) if word == "let" || word == "join")
            && !matches!(
                kind(2),
                Some(TokenKind::Colon | TokenKind::Comma | TokenKind::RBrace)
            )
    }

    #[inline(never)]
    pub(super) fn task_scope(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        self.bump();
        let mut tasks: Vec<Task> = Vec::new();
        while self.at_keyword("let") {
            if tasks.len() == MAX_TASKS {
                return Err(self.task_error_here("a tasks scope admits at most 32 tasks"));
            }
            let task = self.task()?;
            if tasks.iter().any(|earlier| earlier.name == task.name) {
                return Err(self.task_error(
                    format!("duplicate task name `{}`", task.name),
                    task.name_span,
                ));
            }
            tasks.push(task);
        }
        if !self.at_keyword("join") {
            return Err(self.task_error_here(if self.at(&TokenKind::RBrace) {
                "a tasks scope must end with `join` and a task name"
            } else {
                "a tasks scope admits only `let` tasks and a final `join`"
            }));
        }
        let join = self.bump().span;
        if tasks.is_empty() {
            return Err(self.task_error("a tasks scope needs at least one task", join));
        }
        let TokenKind::Ident(joined) = self.current().kind.clone() else {
            return Err(self.task_error_here("`join` needs the name of one task"));
        };
        let joined_span = self.bump().span;
        if !self.at(&TokenKind::RBrace) {
            return Err(self.task_error_here("`join` takes one task name and ends the tasks scope"));
        }
        let end = self.bump().span;
        self.check_task_edges(&tasks)?;
        if !tasks.iter().any(|task| task.name == joined) {
            return Err(self.task_error(
                format!("`join` names `{joined}`, which is not a task of this scope"),
                joined_span,
            ));
        }
        let statements = tasks
            .into_iter()
            .map(|task| Statement::Let {
                syntax: LetSyntax::Task,
                name: task.name,
                name_span: task.name_span,
                mutable: false,
                declared: None,
                value: task.call,
                span: task.span,
            })
            .collect();
        Ok(Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(Expr {
                    kind: ExprKind::Var(joined),
                    span: joined_span,
                }),
            },
            span: start.merge(end),
        })
    }

    /// `let name = callee(argument, ...);` with the cursor at `let`.
    fn task(&mut self) -> Result<Task, Diagnostic> {
        let start = self.bump().span;
        if self.at_keyword("mut") {
            return Err(self.task_error_here("a task binding cannot be mutable"));
        }
        let named = matches!(&self.current().kind, TokenKind::Ident(name)
            if !matches!(name.as_str(), "_" | "true" | "false"));
        if !named {
            return Err(self.task_error_here("a task needs a name after `let`"));
        }
        let (name, name_span) = self.ident("task name")?;
        if self.at(&TokenKind::Colon) {
            return Err(self.task_error_here("a task binding takes no declared type"));
        }
        if !self.take(&TokenKind::Eq) {
            return Err(self.task_error_here("expected `=` after a task name"));
        }
        if !matches!(self.current().kind, TokenKind::Ident(_)) {
            return Err(self.task_error_here("a task must be one direct function call"));
        }
        let (callee, callee_span) = self.ident("task function")?;
        if !self.take(&TokenKind::LParen) {
            return Err(self.task_error_here("a task must be one direct function call"));
        }
        let mut args = Vec::new();
        if !self.at(&TokenKind::RParen) {
            loop {
                if args.len() == MAX_ARGUMENTS {
                    return Err(self.task_error_here("a task call admits at most 8 arguments"));
                }
                args.push(self.task_argument()?);
                if !self.take(&TokenKind::Comma) {
                    break;
                }
            }
        }
        if !self.at(&TokenKind::RParen) {
            return Err(self.task_argument_error());
        }
        let call_span = callee_span.merge(self.bump().span);
        if !self.at(&TokenKind::Semicolon) {
            return Err(self.task_error_here("expected `;` after a task call"));
        }
        let span = start.merge(self.bump().span);
        let call = Expr {
            kind: ExprKind::Call {
                name: callee,
                type_arguments: Vec::new(),
                args,
            },
            span: call_span,
        };
        self.declare_local(&name, None, &call);
        Ok(Task {
            name,
            name_span,
            call,
            span,
        })
    }

    fn task_argument(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.current().clone();
        let kind = match &token.kind {
            TokenKind::Ident(word) if word == "true" || word == "false" => {
                ExprKind::Bool(word == "true")
            }
            TokenKind::Ident(name) => ExprKind::Var(name.clone()),
            TokenKind::Int(_)
            | TokenKind::Int32(_)
            | TokenKind::Uint32(_)
            | TokenKind::Uint8(_)
            | TokenKind::Usize(_)
            | TokenKind::Char(_)
            | TokenKind::Float(_) => self.literal_atom(token.clone())?.kind,
            _ => return Err(self.task_argument_error()),
        };
        self.bump();
        let argument = Expr {
            kind,
            span: token.span,
        };
        if matches!(argument.kind, ExprKind::Var(_)) && self.at_task_field_path() {
            return self.task_field_path(argument);
        }
        Ok(argument)
    }

    /// Whether `.field` steps alone lead from the cursor to the end of the
    /// argument. Anything else leaves the cursor at the first dot, where the
    /// caller refuses the argument.
    fn at_task_field_path(&self) -> bool {
        let kind = |at: usize| self.tokens.get(at).map(|token| &token.kind);
        let mut at = self.cursor;
        while kind(at) == Some(&TokenKind::Dot)
            && matches!(kind(at + 1), Some(TokenKind::Ident(field)) if field != "vec_of")
        {
            at += 2;
        }
        at > self.cursor && matches!(kind(at), Some(TokenKind::Comma | TokenKind::RParen))
    }

    /// The path `at_task_field_path` admitted. Each step nests one level, so it
    /// counts toward the source nesting bound as an ordinary projection does.
    fn task_field_path(&mut self, mut path: Expr) -> Result<Expr, Diagnostic> {
        let outer = std::mem::take(&mut self.levels.height);
        while self.at(&TokenKind::Dot) {
            self.raise(1)?;
            self.bump();
            let (field, field_span) = self.ident("field name after `.`")?;
            path = self.field_read(path, field, field_span);
        }
        self.levels.height = self.levels.height.max(outer);
        Ok(path)
    }

    /// Every dependency on a task of this scope must name an earlier one. Any
    /// other name belongs to the enclosing scope, which the verifier resolves.
    fn check_task_edges(&self, tasks: &[Task]) -> Result<(), Diagnostic> {
        for (index, task) in tasks.iter().enumerate() {
            for (read, span) in task.reads() {
                let Some(target) = tasks.iter().position(|other| other.name == read) else {
                    continue;
                };
                if target < index {
                    continue;
                }
                let name = &task.name;
                let message = if target == index {
                    format!("task `{name}` depends on itself")
                } else if reaches(tasks, target, index) {
                    format!("task dependency cycle between `{name}` and `{read}`")
                } else {
                    format!("task `{name}` uses `{read}` before it is declared")
                };
                return Err(self.task_error(message, span));
            }
        }
        Ok(())
    }

    fn task_argument_error(&self) -> Diagnostic {
        self.task_error_here(
            "a task argument must be a scalar literal, a variable name or an owned byte field path",
        )
        .with_help("bind any other value with `let` before the tasks scope and pass its name")
    }

    fn task_error_here(&self, message: impl Into<String>) -> Diagnostic {
        self.task_error(message, self.current().span)
    }

    fn task_error(&self, message: impl Into<String>, span: Span) -> Diagnostic {
        Diagnostic::error("SPX-P199", message, span)
            .at_path(&self.path)
            .with_help(SHAPE)
    }
}

/// Whether `from` depends on `goal`, directly or through other tasks.
fn reaches(tasks: &[Task], from: usize, goal: usize) -> bool {
    let mut seen = vec![false; tasks.len()];
    let mut pending = vec![from];
    while let Some(index) = pending.pop() {
        if index == goal {
            return true;
        }
        if std::mem::replace(&mut seen[index], true) {
            continue;
        }
        pending.extend(
            tasks[index]
                .reads()
                .filter_map(|(read, _)| tasks.iter().position(|task| task.name == read)),
        );
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::ast::{ExprKind, LetSyntax, Statement};

    fn parse(body: &str) -> Result<crate::ast::Program, crate::diagnostic::Diagnostic> {
        let source = format!(
            "module tasks.test;\n@id(\"f\") fn f(x: i64) -> i64 {{ x }}\n\
             @id(\"g\") fn g(x: i64, y: i64) -> i64 {{ x + y }}\n\
             @id(\"main\") fn main() -> i64 {{ {body} }}\n"
        );
        crate::parse(&source, "tasks.spx")
    }

    #[test]
    fn diamond_keeps_every_task_as_a_marked_let() {
        let program = parse(
            "tasks { let a = f(1); let b = f(a); let c = f(a); let d = g(b, c); \
             let other = f(9); join d }",
        )
        .unwrap();
        let ExprKind::Block { statements, tail } = &program.functions.last().unwrap().body.kind
        else {
            panic!("body block")
        };
        assert!(statements.is_empty());
        let ExprKind::Block { statements, tail } = &tail.kind else {
            panic!("tasks block")
        };
        assert_eq!(statements.len(), 5);
        assert!(statements.iter().all(|statement| matches!(
            statement,
            Statement::Let {
                syntax: LetSyntax::Task,
                mutable: false,
                declared: None,
                value: crate::ast::Expr {
                    kind: ExprKind::Call { .. },
                    ..
                },
                ..
            }
        )));
        assert!(matches!(&tail.kind, ExprKind::Var(name) if name == "d"));
    }

    #[test]
    fn malformed_scopes_have_distinct_messages() {
        for (body, message) in [
            ("tasks { let a = f(1); }", "must end with `join`"),
            ("tasks { join a }", "at least one task"),
            ("tasks { let a = f(1); join b }", "not a task of this scope"),
            ("tasks { let a = f(1); join a; }", "ends the tasks scope"),
            (
                "tasks { let a = f(1); let a = f(2); join a }",
                "duplicate task name",
            ),
            ("tasks { let a = f(a); join a }", "depends on itself"),
            (
                "tasks { let a = f(b); let b = f(c); let c = f(a); join c }",
                "dependency cycle",
            ),
            (
                "tasks { let a = f(b); let b = f(1); join a }",
                "before it is declared",
            ),
            ("tasks { let mut a = f(1); join a }", "cannot be mutable"),
            ("tasks { let a: i64 = f(1); join a }", "no declared type"),
            ("tasks { let a = 1; join a }", "one direct function call"),
            ("tasks { let a = f(f(1)); join a }", "a task argument must"),
            ("tasks { let a = f(1 + 2); join a }", "a task argument must"),
            (
                "tasks { let a = f(1, 2, 3, 4, 5, 6, 7, 8, 9); join a }",
                "at most 8 arguments",
            ),
        ] {
            let error = parse(body).unwrap_err();
            assert_eq!(error.code, "SPX-P199", "{body}: {}", error.message);
            assert!(error.message.contains(message), "{body}: {}", error.message);
        }
    }

    #[test]
    fn field_paths_are_projections_of_a_name() {
        let program = parse("tasks { let a = g(pair.left.size, 1); join a }").unwrap();
        let ExprKind::Block { tail, .. } = &program.functions.last().unwrap().body.kind else {
            panic!("body block")
        };
        let ExprKind::Block { statements, .. } = &tail.kind else {
            panic!("tasks block")
        };
        let Statement::Let { value, .. } = &statements[0] else {
            panic!("task")
        };
        let ExprKind::Call { args, .. } = &value.kind else {
            panic!("call")
        };
        let ExprKind::Project { base, field, .. } = &args[0].kind else {
            panic!("outer field")
        };
        assert_eq!(field, "size");
        let ExprKind::Project { base, field, .. } = &base.kind else {
            panic!("inner field")
        };
        assert_eq!(field, "left");
        assert!(matches!(&base.kind, ExprKind::Var(name) if name == "pair"));
        assert_eq!(
            args[0].span.end - args[0].span.start,
            "pair.left.size".len()
        );
    }

    #[test]
    fn field_paths_depend_on_their_base_task() {
        assert!(parse("tasks { let a = f(1); let b = f(a.x.y); join b }").is_ok());
        for (body, message) in [
            ("tasks { let a = f(a.x); join a }", "depends on itself"),
            (
                "tasks { let a = f(b.x); let b = f(c.x.y); let c = f(a.x); join c }",
                "dependency cycle",
            ),
            (
                "tasks { let a = f(b.x.y); let b = f(1); join a }",
                "before it is declared",
            ),
        ] {
            let error = parse(body).unwrap_err();
            assert_eq!(error.code, "SPX-P199", "{body}: {}", error.message);
            assert!(error.message.contains(message), "{body}: {}", error.message);
        }
    }

    #[test]
    fn other_postfix_arguments_are_refused_where_they_leave_the_name() {
        for (argument, offset) in [
            ("x.y()", 1),
            ("x.y.z(1)", 1),
            ("x.y[0]", 1),
            ("x.y + 1", 1),
            ("x.y?", 1),
            ("x.", 1),
            ("x..y", 1),
            ("x.vec_of", 1),
            ("x[0]", 1),
            ("true.y", 4),
            ("(x).y", 0),
        ] {
            let error = parse(&format!("tasks {{ let a = f({argument}); join a }}")).unwrap_err();
            let plain = parse("tasks { let a = f(+); join a }").unwrap_err();
            assert_eq!(error.code, "SPX-P199", "{argument}: {}", error.message);
            assert_eq!(error.message, plain.message, "{argument}");
            let (at, start) = (error.span.unwrap().start, plain.span.unwrap().start);
            assert_eq!(at, start + offset, "{argument}");
        }
    }

    #[test]
    fn field_path_depth_is_bounded() {
        let scope = |fields: usize| {
            let path = ".x".repeat(fields);
            format!("tasks {{ let a = f(row{path}); join a }}")
        };
        assert!(parse(&scope(100)).is_ok());
        for fields in [128, 300, 5_000] {
            assert_eq!(parse(&scope(fields)).unwrap_err().code, "SPX-P207");
        }
    }

    #[test]
    fn task_count_is_bounded() {
        let scope = |count: usize| {
            let lets: String = (0..count).map(|i| format!("let t{i} = f(1); ")).collect();
            format!("tasks {{ {lets}join t0 }}")
        };
        assert!(parse(&scope(32)).is_ok());
        let error = parse(&scope(33)).unwrap_err();
        assert_eq!(error.code, "SPX-P199");
        assert!(error.message.contains("at most 32 tasks"));
    }

    #[test]
    fn ordinary_names_stay_ordinary() {
        for body in [
            "let tasks = 1; let join = 2; let parallel = 3; tasks + join + parallel",
            "let tasks = true; if tasks { let join = 1; join } else { 0 }",
            "let row = tasks { join: 1 }; row.join",
        ] {
            assert!(parse(body).is_ok(), "{body}");
        }
    }
}
