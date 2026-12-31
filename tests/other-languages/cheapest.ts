interface Item {
  name: string;
  price: number;
  note?: string;
  owner: string | null;
}

function cheapest(items: Item[]): Item | undefined {
  let best: Item | undefined;
  for (const item of items) {
    if (best === undefined || item.price < best.price) {
      best = item;
    }
  }
  return best;
}

function find(items: Item[], name: string): Item | null {
  for (const item of items) {
    if (item.name === name) {
      return item;
    }
  }
  return null;
}

function main() {
  const items: Item[] = [
    { name: "tea", price: 3, owner: null },
    { name: "cake", price: 5, note: "sweet", owner: "Ana" },
  ];
  const best = cheapest(items);
  if (best !== undefined) {
    console.log(best.name);
  }
  if (find(items, "pie") == null) {
    console.log("no pie");
  }
  console.log(items.map((item) => item.name).join(", "));
}
