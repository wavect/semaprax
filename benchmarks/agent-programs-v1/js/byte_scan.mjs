let text = "";
for (let i = 0; i < 500; i++) text += "the quick  brown fox\njumps over a lazy dog ";
const words = (view) => {
  let count = 0;
  let inside = false;
  for (let i = 0; i < view.length; i++) {
    const byte = view[i];
    const letter = byte !== 32 && byte !== 10;
    if (letter && !inside) count += 1;
    inside = letter;
  }
  return count;
};
const view = new TextEncoder().encode(text);
let total = 0;
for (let round = 0; round < 12000; round++) total = (total + words(view) + round) % 1000003;
console.log(total);
