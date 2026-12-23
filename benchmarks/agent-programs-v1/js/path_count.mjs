function ways(row, column) {
  if (row < 0) throw new Error("requires row >= 0");
  if (column < 0 || column > row) return 0;
  return row === 0 ? 1 : ways(row - 1, column - 1) + ways(row - 1, column);
}
console.log(ways(22, 11));
