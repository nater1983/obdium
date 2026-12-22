// Tiny, safe Markdown renderer for AI answers: everything is escaped first,
// then headings, bullet and numbered lists, **bold**, *italic* and `code`
// are turned into HTML. Good enough for short streamed answers.

const esc = (s) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );

function inline(s) {
  return esc(s)
    .replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[^*])\*(?!\s)([^*]+?)\*(?!\*)/g, "$1<em>$2</em>")
    .replace(/`([^`]+?)`/g, "<code>$1</code>");
}

export function renderMarkdown(text) {
  const lines = String(text ?? "").replace(/\r/g, "").split("\n");
  let html = "";
  let list = null; // "ul" | "ol"

  const close = () => {
    if (list) html += `</${list}>`;
    list = null;
  };

  for (const raw of lines) {
    const line = raw.trimEnd();
    let m;
    if (!line.trim()) {
      close();
    } else if ((m = line.match(/^\s*#{1,6}\s+(.*)$/))) {
      close();
      html += `<h5>${inline(m[1])}</h5>`;
    } else if ((m = line.match(/^\s*(?:[-*•]|✅|⚠️|❌)\s+(.*)$/))) {
      if (list !== "ul") {
        close();
        html += "<ul>";
        list = "ul";
      }
      html += `<li>${inline(m[1])}</li>`;
    } else if ((m = line.match(/^\s*\d+[.)]\s+(.*)$/))) {
      if (list !== "ol") {
        close();
        html += "<ol>";
        list = "ol";
      }
      html += `<li>${inline(m[1])}</li>`;
    } else if (/^\s*(---|\*\*\*)\s*$/.test(line)) {
      close();
    } else {
      close();
      html += `<p>${inline(line)}</p>`;
    }
  }
  close();
  return html;
}
