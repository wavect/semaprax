//! Compile beside the unmodified position.rs from Rattle PR #45.
mod position;

fn main() -> std::io::Result<()> {
    let text = std::io::read_to_string(std::io::stdin().lock())?;
    let index = position::LineIndex::new(&text);
    for i in 0..=text.len() {
        if text.is_char_boundary(i)
            && !(i > 0 && text.as_bytes()[i - 1] == b'\r' && text.as_bytes().get(i) == Some(&b'\n'))
        {
            let (line, column) = index.position(i);
            println!("{i} {line} {column} {}", index.offset(line, column));
        }
    }
    Ok(())
}
