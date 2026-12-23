function input() {
  let text = "";
  for (let i = 0; text.length < 1048576; i++) {
    text += "field";
    text += i % 97;
    text += "=";
    text += i;
    text += "\n";
  }
  return text;
}
const text = input();
let start = 0;
let total = 0;
let lines = 0;
while (start < text.length) {
  const end = text.indexOf("\n", start);
  const equals = text.indexOf("=", start);
  const amount = Number.parseInt(text.slice(equals + 1, end), 10);
  total = (total + amount) % 1000003;
  lines += 1;
  start = end + 1;
}
console.log(String(total * 1000000 + lines));
