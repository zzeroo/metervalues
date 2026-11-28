// minimal toast wiring for htmx `HX-Trigger: {"showToast": {...}}`
document.body.addEventListener("showToast", function (event) {
  var el = document.getElementById("toast");
  var detail = event.detail || {};
  el.textContent = detail.message || "";
  el.className = "toast toast-" + (detail.kind || "ok");
  clearTimeout(window.__toastTimer);
  window.__toastTimer = setTimeout(function () { el.textContent = ""; }, 4000);
});
