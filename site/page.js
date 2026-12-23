// The small spreadsheet and report. It does what TALO does: show the change, then wait for an answer.
const cell = document.getElementById("september");
const total = document.getElementById("total");
const ask = document.querySelector(".ask");
const marks = [...document.querySelectorAll("mark[data-from]")];
const others = 32230 + 30440;
const plain = (n) => n.toLocaleString("en-US");
let sold = 34920;
const now = () => ({ september: "$" + plain(sold), total: "$" + plain(sold + others) });
function open(yes) {
  ask.classList.toggle("up", yes);
  ask.inert = !yes;
}

function look() {
  const want = now();
  total.value = want.total.slice(1);
  const changed = marks.filter((m) => m.textContent !== want[m.dataset.from]);
  marks.forEach((m) => m.classList.toggle("old", changed.includes(m)));
  open(changed.length > 0);
  if (!changed.length) return;
  const box = document.createElement("div");
  const list = document.createElement("ul");
  for (const m of changed) {
    const row = document.createElement("li");
    const next = document.createElement("b");
    next.textContent = want[m.dataset.from];
    row.append(m.textContent + " is now ", next);
    list.append(row);
  }
  const answers = document.createElement("span");
  const button = (text, run) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = text;
    b.addEventListener("click", run);
    answers.append(b);
  };
  button("Update the report", () => {
    changed.forEach((m) => (m.textContent = want[m.dataset.from]));
    look();
    cell.focus({ preventScroll: true });
  });
  button("Leave it", () => {
    open(false);
    cell.focus({ preventScroll: true });
  });
  box.append(list, answers);
  ask.replaceChildren(box);
}
cell.addEventListener("input", () => {
  const n = Math.round(Number(cell.value.replace(/[$,\s]/g, "") || NaN));
  if (!(n >= 0 && n <= 999999)) return; // not an amount yet, so the last one stands
  sold = n;
  look();
});
const tidy = () => (cell.value = plain(sold));
cell.addEventListener("focus", () => cell.select());
cell.addEventListener("blur", tidy);
cell.form.addEventListener("submit", (e) => (e.preventDefault(), tidy(), cell.select()));

// Put the visitor's own system first in their eyes.
const where = navigator.userAgentData?.platform ?? navigator.platform ?? "";
const os = /iphone|ipad|android/i.test(navigator.userAgent) ? "" : /mac/i.test(where) ? "mac" : /win/i.test(where) ? "windows" : /linux/i.test(where) ? "linux" : "";
if (os) {
  document.querySelector(`[data-os="${os}"]`).classList.add("yours");
  document.querySelector("[data-download]").textContent = "Download for " + { mac: "Mac", windows: "Windows", linux: "Linux" }[os];
}
