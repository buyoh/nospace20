"""HTML に埋め込む CSS・JS（外部ファイル・CDN は使わない）。"""

CSS = """
:root {
  --bg: #ffffff; --fg: #1f2328; --muted: #656d76; --border: #d0d7de; --panel: #f6f8fa;
  --pass: #1a7f37; --fail: #cf222e; --na: #8c959f; --warn: #9a6700; --link: #0969da;
  --add-bg: #dafbe1; --del-bg: #ffebe9; --hunk: #8250df;
  --chip-bg: #eaeef2; --chip-on: #0969da; --chip-on-fg: #ffffff;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #0d1117; --fg: #e6edf3; --muted: #8d96a0; --border: #30363d; --panel: #161b22;
    --pass: #3fb950; --fail: #f85149; --na: #6e7681; --warn: #d29922; --link: #4493f8;
    --add-bg: #12261e; --del-bg: #25171c; --hunk: #a371f7;
    --chip-bg: #21262d; --chip-on: #1f6feb; --chip-on-fg: #ffffff;
  }
}
* { box-sizing: border-box; }
body { margin: 0 auto; max-width: 1200px; padding: 16px; background: var(--bg); color: var(--fg);
  font: 14px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; }
a { color: var(--link); }
h1 { font-size: 22px; margin: 8px 0; }
h2 { font-size: 17px; margin: 24px 0 8px; }
.muted { color: var(--muted); }
table { border-collapse: collapse; width: 100%; }
th, td { border-bottom: 1px solid var(--border); padding: 4px 8px; text-align: left; vertical-align: top; }
th { color: var(--muted); font-weight: 600; }
td.num { text-align: right; font-variant-numeric: tabular-nums; }
.pass { color: var(--pass); } .fail { color: var(--fail); } .na { color: var(--na); }
.weak { opacity: 0.6; }
.failed { color: var(--fail); font-weight: 600; }
.chips { display: flex; flex-wrap: wrap; gap: 6px; margin: 6px 0; }
.chip { border: 1px solid var(--border); background: var(--chip-bg); color: var(--fg);
  border-radius: 12px; padding: 2px 10px; cursor: pointer; font: inherit; }
.chip.on { background: var(--chip-on); color: var(--chip-on-fg); border-color: var(--chip-on); }
.badge { display: inline-block; border: 1px solid var(--border); border-radius: 8px; padding: 0 6px;
  font-size: 12px; color: var(--muted); margin-left: 6px; }
.legend { background: var(--panel); border: 1px solid var(--border); border-radius: 6px; padding: 8px 12px;
  margin: 8px 0; font-size: 13px; }
details.test { border-bottom: 1px solid var(--border); }
details.test > summary { display: grid; grid-template-columns: 56px 100px 1fr 110px 190px 190px;
  gap: 8px; padding: 4px 0; cursor: pointer; list-style: none; }
details.test > summary::-webkit-details-marker { display: none; }
.head-row { display: grid; grid-template-columns: 56px 100px 1fr 110px 190px 190px; gap: 8px;
  color: var(--muted); font-weight: 600; border-bottom: 1px solid var(--border); padding: 4px 0; }
.path { overflow-wrap: anywhere; }
.body { padding: 8px 0 16px 16px; }
.cols { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
.box { border: 1px solid var(--border); border-radius: 6px; padding: 8px; background: var(--panel); min-width: 0; }
.box h4 { margin: 0 0 6px; font-size: 13px; }
pre { margin: 4px 0; padding: 6px; background: var(--bg); border: 1px solid var(--border); border-radius: 4px;
  overflow-x: auto; font: 12px/1.4 ui-monospace, SFMono-Regular, Menlo, monospace; white-space: pre; }
pre.diff span { display: block; }
pre.diff .add { background: var(--add-bg); } pre.diff .del { background: var(--del-bg); }
pre.diff .hunk { color: var(--hunk); } pre.diff .hdr { color: var(--muted); }
.omit { color: var(--warn); }
.label { color: var(--muted); font-size: 12px; margin-top: 6px; }
.hidden { display: none !important; }
@media (max-width: 800px) {
  details.test > summary, .head-row { grid-template-columns: 50px 1fr; }
  .cols { grid-template-columns: 1fr; }
}
"""

# 種類と分類の 2 軸でそれぞれ OR、軸の間は AND。JS が無効なら全行が見える
JS = """
(function () {
  var active = { kind: new Set(), cls: new Set() };
  function apply() {
    document.querySelectorAll('details.test').forEach(function (row) {
      var okKind = active.kind.size === 0 || active.kind.has(row.dataset.kind);
      var okCls = active.cls.size === 0 || active.cls.has(row.dataset.cls);
      row.classList.toggle('hidden', !(okKind && okCls));
    });
  }
  document.querySelectorAll('button.chip').forEach(function (chip) {
    chip.addEventListener('click', function () {
      var set = active[chip.dataset.axis];
      var value = chip.dataset.value;
      if (set.has(value)) { set.delete(value); } else { set.add(value); }
      chip.classList.toggle('on', set.has(value));
      apply();
    });
  });
})();
"""
