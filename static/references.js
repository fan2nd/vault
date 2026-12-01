'use strict';

function referencesFrom(snapshot, source, targetId) {
  const rows = [];
  for (const {field, cells, scope} of itemFieldEntries(snapshot, source)) {
    if (field.kind !== 'reference') continue;
    for (const cell of cells) {
      if (cell.value === targetId) rows.push({source, attribute:field, role:cell.role || '', scope});
    }
  }
  if (source.references?.includes(targetId)) {
    rows.push({source, attribute:{name:'资料引用'}, role:'', scope:'references'});
  }
  return rows;
}

function incomingReferencesPanel(targetId) {
  const rows = all(db.items)
    .flatMap(source => referencesFrom(db, source, targetId))
    .sort((a, b) => a.source.name.localeCompare(b.source.name)
      || a.attribute.name.localeCompare(b.attribute.name) || a.role.localeCompare(b.role));
  if (!rows.length) return empty('还没有物料或资料使用这条记录');
  return table(['使用这份记录的物料或资料', '种类', '关联属性', '关联说明'], pageData(rows).map(({source, attribute, role}) =>
    `<tr><td>${link(source.name, 'item', source.id)}</td><td>${esc(db.definitions[source.definition_id]?.name || '未分类')}</td>
       <td title="${esc(attribute.name)}">${esc(attribute.name)}</td>
       <td title="${esc(role)}">${esc(role || '—')}</td></tr>`), ['32%', '22%', '23%', '23%']);
}

async function showReferenceCycles() {
  const closeButton = '<button id="rc-close">关闭</button>';
  function show(body, actions) {
    dialog('检查循环引用', `<div class="body">${body}</div>`, actions + closeButton);
    onCancel = hide;
    $('#rc-close').onclick = hide;
  }
  show('<p id="rc-loading" role="status">正在检查引用…</p>', '');
  const loading = $('#rc-loading');
  let report;
  try {
    report = await api('/api/reference-cycles');
  } catch (error) {
    if ($('#editor').open && $('#rc-loading') === loading) {
      hide();
      throw error;
    }
    return;
  }
  if (!$('#editor').open || $('#rc-loading') !== loading) return;
  if (!report.cycles.length) {
    show('<p>未发现对象之间的循环引用。</p>', '');
    return;
  }

  let cycleIndex = 0;
  let edgeIndex = 0;
  function showEdge() {
    const {path, description} = report.cycles[cycleIndex];
    const source = db.items[path[edgeIndex]];
    const targetId = path[edgeIndex + 1];
    const rows = source ? referencesFrom(db, source, targetId) : [];
    const names = [...new Set(rows.map(r => r.attribute.name + (r.role ? ' · ' + r.role : '')))].join('、');
    const edges = path.length - 1;
    show(`<div class="subpager" style="margin-top:0"><small>路径 ${cycleIndex + 1} / ${report.cycles.length}</small>
          <button id="rc-prev" ${cycleIndex ? '' : 'disabled'}>上一条路径</button>
          <button id="rc-next" ${cycleIndex + 1 < report.cycles.length ? '' : 'disabled'}>下一条路径</button></div>
          <button id="rc-path" class="link" title="${esc(description)}">${esc(description)}</button>
          <div class="details">
            <div><small>引用来源</small><div class="truncate">${esc(source?.name || path[edgeIndex])}</div></div>
            <div><small>指向对象</small><div class="truncate">${esc(db.items[targetId]?.name || targetId)}</div></div>
            <div class="wide truncate" title="${esc(names)}"><small>属性 / 关联说明</small>${esc(names || '请刷新资料后重新检查')}</div>
          </div>
          <div class="subpager"><small>第 ${edgeIndex + 1} 段 / 共 ${edges} 段</small>
            <button id="rc-prev-edge" ${edgeIndex ? '' : 'disabled'}>上一段</button>
            <button id="rc-next-edge" ${edgeIndex + 1 < edges ? '' : 'disabled'}>下一段</button></div>`,
        `<button id="rc-edit" class="primary" ${rows.length ? '' : 'disabled'}>修改这条关联</button>`);
    $('#rc-prev').onclick = () => { cycleIndex--; edgeIndex = 0; showEdge(); };
    $('#rc-next').onclick = () => { cycleIndex++; edgeIndex = 0; showEdge(); };
    $('#rc-prev-edge').onclick = () => { edgeIndex--; showEdge(); };
    $('#rc-next-edge').onclick = () => { edgeIndex++; showEdge(); };
    $('#rc-edit').onclick = () => {
      hide();
      detail = source.id;
      detailTab = 'values';
      page = 0;
      render();
      const row = rows[0];
      const fieldId = ['public','own'].includes(row.scope) ? row.scope+':'+row.attribute.id : row.attribute.id;
      editItem(source.id, {step: row.scope === 'references' ? 'basic' : 'values', fieldId});
    };
    $('#rc-path').onclick = () => {
      const pages = textPages(description);
      let index = 0;
      function drawPath() {
        show(`<p class="read-value">${esc(pages[index])}</p>`,
          `<button id="rc-return">返回路径</button><button id="rc-before" ${index ? '' : 'disabled'}>上一页</button>
           <span>${index + 1} / ${pages.length}</span>
           <button id="rc-after" ${index + 1 < pages.length ? '' : 'disabled'}>下一页</button>`);
        $('#rc-return').onclick = onCancel = showEdge;
        $('#rc-before').onclick = () => { index--; drawPath(); };
        $('#rc-after').onclick = () => { index++; drawPath(); };
      }
      drawPath();
    };
  }
  showEdge();
}
