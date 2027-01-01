// Text and edges on the page that are too faint for what is behind them (WCAG AA: 4.5, or 3 for
// large text, fields and cards). Returns [contrast, text, where] for each. Looks at what is drawn,
// so it also sees mixed colours and our own ones on the background of somebody else's theme.
const probe = document.createElement("canvas");
probe.width = probe.height = 1;
const pen = probe.getContext("2d", { willReadFrequently: true });
const rgba = (colour) => {
  pen.clearRect(0, 0, 1, 1);
  pen.fillStyle = colour;
  pen.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = pen.getImageData(0, 0, 1, 1).data;
  return [r, g, b, a / 255];
};
const over = (top, below) => [0, 1, 2].map((i) => top[i] * top[3] + below[i] * (1 - top[3]));
const luminance = (c) =>
  c.reduce((sum, v, i) => {
    const s = v / 255;
    return sum + [0.2126, 0.7152, 0.0722][i] * (s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4);
  }, 0);
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};
const behind = (el) => {
  const layers = [];
  for (let e = el; e; e = e.parentElement) {
    layers.push(rgba(getComputedStyle(e).backgroundColor));
    if (layers.at(-1)[3] > 0.99) break;
  }
  return layers.reverse().reduce((below, layer) => over(layer, below), [255, 255, 255]);
};
const faint = new Map();
const note = (ratio, text, el) => {
  const where = `${el.tagName.toLowerCase()}.${String(el.className).replaceAll(" ", ".")}`;
  if (!faint.has(where)) faint.set(where, [Number(ratio.toFixed(2)), text.slice(0, 30), where]);
};
const shown = (el) => {
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.bottom > 0 && r.top < innerHeight;
};

const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
while (texts.nextNode()) {
  const el = texts.currentNode.parentElement;
  const text = texts.currentNode.textContent.trim();
  // The terminal has its own colours, and what can't be used may be faint.
  if (!text || !el || !shown(el)) continue;
  if (el.closest(".xterm, script, style, .sr-only, [disabled], [hidden]")) continue;
  if (el.closest(arguments[0] || "nothing")) continue;
  const style = getComputedStyle(el);
  const colour = rgba(style.color);
  for (let e = el; e; e = e.parentElement) colour[3] *= Number(getComputedStyle(e).opacity);
  const back = behind(el);
  const ratio = contrast(over(colour, back), back);
  const size = Number.parseFloat(style.fontSize);
  const large = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700);
  if (ratio < (large ? 3 : 4.5) - 0.02) note(ratio, text, el);
}
for (const el of document.querySelectorAll(".home-card")) {
  const back = behind(el.parentElement);
  const ratio = contrast(over(rgba(getComputedStyle(el).borderTopColor), back), back);
  if (shown(el) && ratio < 2.98) note(ratio, "its edge", el);
}
return [...faint.values()];
