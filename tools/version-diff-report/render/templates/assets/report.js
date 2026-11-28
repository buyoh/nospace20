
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
