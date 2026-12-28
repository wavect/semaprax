//! Classes as people write them (#3068): each prints what the program computes
//! by hand.

use super::default_prints;
use semaprax::{format, graph, parse};
use std::path::Path;

const STACK: &str = r#"class Stack {
    items: Vec<i64>,
    fn new() -> Self { Self { items: [] } }
    fn push(self, x: i64) { self.items.push(x); }
    fn pop(self) -> Option<i64> {
        if self.items.len() == 0 { return None; }
        Some(self.items.pop())
    }
    fn peek(self) -> i64 { self.items[self.items.len() - 1] }
    fn size(self) -> i64 { self.items.len() }
    fn is_empty(self) -> bool { self.items.len() == 0 }
}

fn main() {
    let mut stack = Stack::new();
    for i in 1..6 { stack.push(i * i); }
    println("{stack.size()} {stack.peek()}");
    let top = stack.pop();
    match top { Some(x) => println(x), None => println("empty") }
    let mut sum = 0;
    while !stack.is_empty() {
        if let Some(x) = stack.pop() { sum += x; }
    }
    println(sum);
    println(stack.pop().is_none());
}
"#;

const QUEUE: &str = r#"record Job { name: string, cost: i64 }

class Queue {
    jobs: Vec<Job>,
    done: i64,
    fn new() -> Queue { Queue { jobs: [], done: 0 } }
    fn add(self, name: string, cost: i64) { self.jobs.push(Job { name: name, cost: cost }); }
    fn next(self) -> Job {
        self.done += 1;
        self.jobs.remove(0)
    }
    fn left(self) -> i64 { self.jobs.len() }
}

fn main() {
    let mut queue = Queue::new();
    queue.add("build", 3);
    queue.add("test", 5);
    queue.add("ship", 1);
    let mut total = 0;
    while queue.left() > 0 {
        let job = queue.next();
        total += job.cost;
        println("{queue.done}. {job.name} {job.cost}");
        if job.name == "test" { queue.add("fix", 2); }
    }
    println("{total} {queue.done}");
}
"#;

const ACCOUNT: &str = r#"class Account {
    owner: string,
    balance: i64,
    log: Vec<string>,
    fn new(owner: string) -> Self { Self { owner, balance: 0, log: [] } }
    fn deposit(self, amount: i64) {
        self.balance += amount;
        self.log.push(f"+{amount}");
    }
    fn withdraw(self, amount: i64) -> Result<i64, string> {
        if amount > self.balance { return Err(f"{self.owner} has only {self.balance}"); }
        self.balance -= amount;
        self.log.push(f"-{amount}");
        Ok(self.balance)
    }
    fn show(self) -> string { f"{self.owner}: {self.balance} [{self.log.join(" ")}]" }
}

fn main() {
    let mut account = Account::new("Ann");
    account.deposit(100);
    for amount in [30, 90, 70] {
        match account.withdraw(amount) {
            Ok(left) => println("left {left}"),
            Err(why) => println("no: {why}"),
        }
    }
    println(account.show());
}
"#;

const INVENTORY: &str = r#"class Inventory {
    stock: Map<string, i64>,
    prices: Map<string, f64>,
    fn new() -> Self { Self { stock: {}, prices: {} } }
    fn add(self, name: string, count: i64, price: f64) {
        self.stock[name] = self.stock.get(name).unwrap_or(0) + count;
        self.prices[name] = price;
    }
    fn sell(self, name: string, count: i64) -> bool {
        let have = self.stock.get(name).unwrap_or(0);
        if have < count { return false; }
        self.stock[name] = have - count;
        true
    }
    fn value(self) -> f64 {
        let mut total = 0.0;
        for (name, count) in self.stock { total += count as f64 * self.prices[name]; }
        total
    }
}

fn main() {
    let mut shop = Inventory::new();
    shop.add("pen", 10, 1.5);
    shop.add("cap", 2, 9.25);
    shop.add("pen", 5, 1.25);
    println(shop.sell("pen", 4));
    println(shop.sell("cap", 3));
    println(shop.sell("bag", 1));
    println("{shop.stock["pen"]} {shop.stock["cap"]} {shop.value():.2}");
}
"#;

const LRU: &str = r#"class LRU {
    cap: usize,
    order: Vec<i64>,
    values: Map<i64, string>,
    hits: i64,
    fn new(cap: usize) -> Self { Self { cap: cap, order: [], values: {}, hits: 0 } }
    fn touch(self, key: i64) {
        self.order = self.order.filter(|k| k != key);
        self.order.push(key);
    }
    fn get(self, key: i64) -> string {
        if !self.values.contains_key(key) { return "-"; }
        self.touch(key);
        self.hits += 1;
        self.values[key]
    }
    fn put(self, key: i64, value: string) {
        self.touch(key);
        self.values[key] = value;
        if self.order.len() > self.cap {
            let old = self.order.remove(0);
            self.values.remove(old);
        }
    }
}

fn main() {
    let mut cache = LRU::new(2);
    cache.put(1, "one");
    cache.put(2, "two");
    println(cache.get(1));
    cache.put(3, "three");
    println(cache.get(2));
    println(cache.get(3));
    cache.put(1, "uno");
    println(cache.get(1));
    println("{cache.hits} {cache.order}");
}
"#;

const MATRIX: &str = r#"class Matrix {
    rows: usize,
    cols: usize,
    cells: Vec<Vec<i64>>,
    fn new(rows: usize, cols: usize) -> Self {
        let mut cells: Vec<Vec<i64>> = [];
        for r in 0..rows { cells.push([0; cols]); }
        Self { rows, cols, cells }
    }
    fn set(self, r: usize, c: usize, x: i64) { self.cells[r][c] = x; }
    fn get(self, r: usize, c: usize) -> i64 { self.cells[r][c] }
    fn times(self, other: Matrix) -> Matrix {
        let mut out = Matrix::new(self.rows, other.cols);
        for r in 0..self.rows {
            for c in 0..other.cols {
                let mut sum = 0;
                for k in 0..self.cols { sum += self.cells[r][k] * other.cells[k][c]; }
                out.set(r, c, sum);
            }
        }
        out
    }
    fn trace(self) -> i64 {
        let mut sum = 0;
        for i in 0..self.rows { sum += self.cells[i][i]; }
        sum
    }
}

fn main() {
    let mut a = Matrix::new(2, 3);
    let mut b = Matrix::new(3, 2);
    for r in 0usize..2usize { for c in 0usize..3usize { a.set(r, c, (r * 3 + c) as i64); b.set(c, r, (r + c) as i64); } }
    let p = a.times(b);
    println("{p.get(0, 0)} {p.get(0, 1)} {p.get(1, 0)} {p.get(1, 1)} {p.trace()}");
}
"#;

const PARSER: &str = r#"class Parser {
    text: Vec<string>,
    pos: usize,
    fn new(source: string) -> Self { Self { text: source.split(" "), pos: 0 } }
    fn done(self) -> bool { self.pos >= self.text.len() }
    fn peek(self) -> string {
        if self.pos < self.text.len() { self.text[self.pos] } else { "" }
    }
    fn next(self) -> string {
        let token = self.peek();
        self.pos += 1;
        token
    }
    fn term(self) -> i64 {
        let mut value = string_to_i64(self.next()).unwrap_or(0);
        while self.peek() == "*" {
            self.next();
            value *= string_to_i64(self.next()).unwrap_or(0);
        }
        value
    }
    fn sum(self) -> i64 {
        let mut value = self.term();
        while !self.done() {
            let op = self.next();
            let right = self.term();
            if op == "+" { value += right; } else { value -= right; }
        }
        value
    }
}

fn main() {
    let mut parser = Parser::new("2 + 3 * 4 - 5 * 2 * 1 + 7");
    println(parser.sum());
    println(parser.pos);
}
"#;

const EVENTS: &str = r#"record Event { at: i64, kind: string, text: string }

class EventLog {
    events: Vec<Event>,
    counts: Map<string, i64>,
    fn new() -> Self { Self { events: [], counts: {} } }
    fn record_event(self, at: i64, kind: string, text: string) {
        self.events.push(Event { at, kind, text });
        self.counts[kind] = self.counts.get(kind).unwrap_or(0) + 1;
    }
    fn since(self, at: i64) -> Vec<Event> { self.events.filter(|e| e.at >= at) }
    fn last(self) -> string { self.events[self.events.len() - 1].text }
}

fn main() {
    let mut log = EventLog::new();
    log.record_event(1, "info", "start");
    log.record_event(4, "warn", "slow");
    log.record_event(6, "info", "stop");
    for event in log.since(4) { println("{event.at} {event.kind}: {event.text}"); }
    println("{log.counts["info"]} {log.counts["warn"]} {log.last()}");
}
"#;

const GRAPH: &str = r#"class Graph {
    edges: Vec<Vec<usize>>,
    fn new(n: usize) -> Self {
        let mut edges: Vec<Vec<usize>> = [];
        for i in 0..n { edges.push([]); }
        Self { edges }
    }
    fn connect(self, a: usize, b: usize) {
        self.edges[a].push(b);
        self.edges[b].push(a);
    }
    fn degree(self, a: usize) -> usize { self.edges[a].len() }
    fn distances(self, start: usize) -> Vec<i64> {
        let mut dist = [-1; self.edges.len()];
        let mut queue = [start];
        dist[start] = 0;
        while queue.len() > 0 {
            let at = queue.remove(0);
            for next in self.edges[at] {
                if dist[next] < 0 {
                    dist[next] = dist[at] + 1;
                    queue.push(next);
                }
            }
        }
        dist
    }
}

fn main() {
    let mut graph = Graph::new(6);
    graph.connect(0, 1);
    graph.connect(1, 2);
    graph.connect(2, 3);
    graph.connect(0, 4);
    graph.connect(4, 3);
    println(graph.distances(0));
    println("{graph.degree(0)} {graph.degree(5)}");
}
"#;

const HEAP: &str = r#"record Task { priority: i64, name: string }

class PriorityQueue {
    tasks: Vec<Task>,
    fn new() -> Self { Self { tasks: [] } }
    fn push(self, priority: i64, name: string) {
        self.tasks.push(Task { priority, name });
        let mut i = self.tasks.len() - 1;
        while i > 0 {
            let parent = (i - 1) / 2;
            if self.tasks[parent].priority <= self.tasks[i].priority { break; }
            let up = self.tasks[i];
            self.tasks[i] = self.tasks[parent];
            self.tasks[parent] = up;
            i = parent;
        }
    }
    fn pop(self) -> Task {
        let mut best = 0;
        for i in 1..self.tasks.len() {
            if self.tasks[i].priority < self.tasks[best].priority { best = i; }
        }
        self.tasks.remove(best)
    }
    fn is_empty(self) -> bool { self.tasks.is_empty() }
}

fn main() {
    let mut queue = PriorityQueue::new();
    queue.push(5, "sleep");
    queue.push(1, "eat");
    queue.push(3, "code");
    queue.push(2, "walk");
    println(queue.tasks[0].name);
    while !queue.is_empty() {
        let task = queue.pop();
        println("{task.priority} {task.name}");
    }
}
"#;

const CACHE: &str = r#"module t;
class Cache {
    keys: Vec<string>, vals: Map<string, i64>, cap: usize,
    fn put(mut self, k: string, v: i64) {
        self.keys = self.keys.filter(|x| x != k);
        self.keys.push(k);
        self.vals[k] = v;
        if self.keys.len() > self.cap { let old = self.keys.remove(0); self.vals.remove(old); }
    }
}
fn split(s: string) -> Result<Vec<i64>, string> { if s == "" { return Err("empty"); } Ok([string_len(s), 7]) }
fn total(s: string) -> Result<i64, string> { let v = split(s)?; Ok(v.sum()) }
fn main() {
    let mut c = Cache { keys: [], vals: {}, cap: 2 };
    c.put("a", 1); c.put("b", 2); c.put("a", 3); c.put("c", 4);
    println(f"{c.keys.join(", ")} {c.vals["a"]} {c.vals.len()}");
    match total("abc") { Ok(n) => println(n), Err(e) => println(e) }
    match total("") { Ok(n) => println(n), Err(e) => println(e) }
    let v = [1, 2, 3, 4]; println(v[1..3]);
}
"#;

#[test]
fn a_stack() {
    default_prints(STACK, 0, "5 25\n25\n30\ntrue\n");
}

#[test]
fn a_queue_of_jobs() {
    default_prints(
        QUEUE,
        0,
        "1. build 3\n2. test 5\n3. ship 1\n4. fix 2\n11 4\n",
    );
}

#[test]
fn a_bank_account() {
    default_prints(
        ACCOUNT,
        0,
        "left 70\nno: Ann has only 70\nleft 0\nAnn: 0 [+100 -30 -70]\n",
    );
}

#[test]
fn an_inventory() {
    default_prints(INVENTORY, 0, "true\nfalse\nfalse\n11 2 32.25\n");
}

#[test]
fn a_least_recently_used_cache() {
    default_prints(LRU, 0, "one\n-\nthree\nuno\n3 [3, 1]\n");
}

#[test]
fn a_matrix() {
    default_prints(MATRIX, 0, "5 8 14 26 31\n");
}

#[test]
fn the_state_of_a_parser() {
    default_prints(PARSER, 0, "11\n13\n");
}

#[test]
fn an_event_log() {
    default_prints(EVENTS, 0, "4 warn: slow\n6 info: stop\n2 1 stop\n");
}

#[test]
fn a_graph() {
    default_prints(GRAPH, 0, "[0, 1, 2, 2, 1, -1]\n2 0\n");
}

#[test]
fn a_priority_queue() {
    default_prints(HEAP, 0, "eat\n1 eat\n2 walk\n3 code\n5 sleep\n");
}

#[test]
fn a_cache_in_a_module() {
    default_prints(CACHE, 0, "a, c 3 2\n10\nempty\n[2, 3]\n");
}

#[test]
fn the_canonical_text_is_the_same_program() {
    for source in [
        STACK, QUEUE, ACCOUNT, INVENTORY, LRU, MATRIX, PARSER, EVENTS, GRAPH, HEAP, CACHE,
    ] {
        let path = Path::new("classes.spx");
        let program = parse(source, path).unwrap();
        let text = format::canonical(&program);
        let again = parse(&text, path).unwrap();
        assert_eq!(text, format::canonical(&again));
        assert_eq!(
            graph::to_json(&program).unwrap(),
            graph::to_json(&again).unwrap()
        );
    }
}

/// A file that ends or begins anywhere is refused or read, and nothing panics.
#[test]
fn a_file_may_end_and_begin_anywhere() {
    let path = Path::new("classes.spx");
    for (at, _) in CACHE.char_indices().step_by(3) {
        let _ = parse(&CACHE[..at], path);
        let _ = parse(&CACHE[at..], path);
    }
}

/// A number for a field declared `usize` or `i64` is read as in a `let`.
#[test]
fn a_field_takes_a_length_and_a_plain_number() {
    default_prints(
        "record Page { size: usize, count: i64 }\nfn main() { let v = [1, 2]; let p = Page { size: 20, count: v.len() }; println(\"{p.size} {p.count}\"); }\n",
        0,
        "20 2\n",
    );
}
