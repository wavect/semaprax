let text = "";
for (let i = 0; i < 200000; i++) {
  text += "item ";
  text += i;
  text += "\n";
}
console.log(Buffer.byteLength(text));
