// Table sort
function sortTable(table, colIndex) {
  var rows = Array.from(table.querySelectorAll('tbody tr'));
  var th = table.querySelectorAll('thead th')[colIndex];
  var asc = !th.classList.contains('sorted-asc');
  table.querySelectorAll('thead th').forEach(function(h) {
    h.classList.remove('sorted-asc', 'sorted-desc');
  });
  th.classList.add(asc ? 'sorted-asc' : 'sorted-desc');
  rows.sort(function(a, b) {
    var av = a.cells[colIndex] ? a.cells[colIndex].getAttribute('data-v') || a.cells[colIndex].textContent : '';
    var bv = b.cells[colIndex] ? b.cells[colIndex].getAttribute('data-v') || b.cells[colIndex].textContent : '';
    var an = parseFloat(av), bn = parseFloat(bv);
    if (!isNaN(an) && !isNaN(bn)) { return asc ? an - bn : bn - an; }
    return asc ? av.localeCompare(bv) : bv.localeCompare(av);
  });
  var tbody = table.querySelector('tbody');
  rows.forEach(function(r) { tbody.appendChild(r); });
}
document.querySelectorAll('table.sortable').forEach(function(table) {
  table.querySelectorAll('thead th').forEach(function(th, i) {
    th.addEventListener('click', function() { sortTable(table, i); });
  });
});

// Detail section expand/collapse
document.querySelectorAll('.detail-header').forEach(function(header) {
  header.addEventListener('click', function() {
    var body = header.nextElementSibling;
    body.classList.toggle('open');
  });
});

// Click on name column to expand detail section
document.querySelectorAll('td.name-col[data-detail]').forEach(function(td) {
  td.addEventListener('click', function() {
    var id = td.getAttribute('data-detail');
    var body = document.getElementById(id);
    if (body) {
      body.classList.add('open');
      body.scrollIntoView({behavior: 'smooth', block: 'start'});
    }
  });
});
