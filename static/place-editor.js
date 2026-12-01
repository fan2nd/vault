'use strict';

function editPlace(id, modelId, {onSaved, onBack} = {}) {
  const previous = db.places[id];
  const draft = {
    id: previous?.id || '',
    name: previous?.name || '',
    parent_id: previous ? previous.parent_id : locationId,
    model_id: previous ? previous.model_id : modelId || null,
    revision: previous?.revision || 0
  };
  const descendants = new Set();
  if (previous) {
    // Walk once from the current node. Siblings and ancestors remain valid parents.
    const children = new Map();
    for (const place of all(db.places)) {
      if (!children.has(place.parent_id)) children.set(place.parent_id, []);
      children.get(place.parent_id).push(place.id);
    }
    const pending = [id];
    while (pending.length) {
      const next = pending.pop();
      if (descendants.has(next)) continue;
      descendants.add(next);
      for (const child of children.get(next) || []) pending.push(child);
    }
  }
  const parents = all(db.places)
    .filter(place => !descendants.has(place.id))
    .map(place => ({id: place.id, name: place.path}))
    .sort((a, b) => a.name.localeCompare(b.name));
  const models = all(db.items).filter(item => item.container);
  const parentDirty = editorDirty;
  if (onBack) editorDirty = false;
  dialog(previous ? '编辑位置' : modelId ? '登记收纳盒' : '新建位置',
    `<div class="body place-form">
      <div class="formgrid">
        <label>名称<input id="p-name" value="${esc(draft.name)}" required aria-describedby="p-error"></label>
        <label>上级位置<select id="p-parent">${options(parents, draft.parent_id, '根位置')}</select></label>
      </div>
      <label>收纳盒型号<select id="p-model">${options(models, draft.model_id, '普通位置')}</select></label>
      <div class="place-preview"><small>位置全称</small><output id="p-path"></output></div>
      <span class="form-error" id="p-error" role="status"></span>
    </div>`,
    '<button id="cancel">取消</button><button id="save" class="primary">保存位置</button>');
  function updatePreview() {
    draft.name = $('#p-name').value.trim();
    draft.parent_id = $('#p-parent').value || null;
    draft.model_id = $('#p-model').value || null;
    $('#p-path').textContent = [db.places[draft.parent_id]?.path, draft.name || '待填名称'].filter(Boolean).join(' / ');
    $('#p-error').textContent = '';
    $('#save').textContent = onSaved ? '保存并使用此位置' : draft.model_id ? '保存收纳盒' : '保存位置';
  }
  $('#p-name').oninput = updatePreview;
  $('#p-parent').onchange = updatePreview;
  $('#p-model').onchange = updatePreview;
  updatePreview();
  onCancel = () => cancelGuard(() => {
    if (onBack) { editorDirty = parentDirty; onBack(); }
    else hide();
  });
  $('#cancel').onclick = onCancel;
  $('#save').onclick = () => act(async () => {
    updatePreview();
    if (!draft.name) {
      $('#p-error').textContent = '请填写位置名称';
      $('#p-name').focus();
      return;
    }
    const saved = await api('/api/places', previous ? 'PUT' : 'POST', draft);
    if (onSaved) {
      const parentPath = db.places[saved.parent_id]?.path;
      db.places[saved.id] = {...saved, path: [parentPath, saved.name].filter(Boolean).join(' / ')};
      if (saved.model_id && !previous) db.items[saved.model_id].quantity++;
      editorDirty = parentDirty;
      returnToDraft(saved.id, onSaved);
    } else {
      await completeSave(() => { locationId = saved.id; page = 0; });
    }
  });
}
