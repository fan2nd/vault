'use strict';
const attributeTypes={text:'文本',number:'数值',range:'数值范围',boolean:'是 / 否',date:'日期',option:'枚举',url:'网页链接',reference:'关联物料或资料',file:'关联文件'};
let catalogFilter={attribute:'',text:'',min:'',max:'',sort:'',direction:'asc'};
function boundField(attributes, binding) {
  const attribute = attributes[binding.attribute_id];
  return {...attribute, ...binding, id: binding.binding_id || binding.attribute_id, name: binding.label || attribute.name};
}
function hydrateSnapshot(raw) {
  for (const d of Object.values(raw.definitions)) {
    d.bindings = d.fields;
    d.fields = d.bindings.map(b => boundField(raw.attributes,b));
  }
  return raw;
}
function catalogField(definitionId, fieldId) {
  return db.definitions[definitionId]?.fields.find(f => f.id === fieldId);
}
function attributeCaption(a){return `${a.name} · ${attributeTypes[a.kind]}${a.unit?' / '+a.unit:''} · ${a.id.slice(0,8)}`}
function renderKinds() {
  title('种类库', btn('字段整理','organize') + btn('新建种类','new-definition','',true));
  const rows = defs();
  $('#content').innerHTML = rows.length
    ? table(['种类名称','已选属性','查看记录','操作'], pageData(rows).map(d =>
      `<tr><td>${link(d.caption,'edit-definition',d.id)}</td><td>${d.fields.length} 项</td>
       <td>${link('物料','browse-material',d.id)} ${link('基础资料','browse-list',d.id)}</td>
       <td><button class="link remove-kind" data-remove-kind="${esc(d.id)}" aria-label="移除种类 ${esc(d.caption)}">移除</button></td></tr>`),
       ['40%','15%','30%','15%'])
    : empty('还没有种类', btn('新建种类','new-definition','',true));
  $('#content').querySelectorAll('[data-remove-kind]').forEach(button => {
    button.onclick = () => act(() => previewKindRemoval(button.dataset.removeKind));
  });
}

async function previewKindRemoval(id, notice = '') {
  const preview = await api('/api/definitions/removal-preview','POST',{id});
  if (view !== 'definitions') return;
  const {material_count, list_count, blockers} = preview;
  const move = material_count + list_count > 0;
  const action = move ? '全部移到未分类并移除种类' : '移除种类';
  const state = {page:0, reserveRows:4};
  const labels = {attribute:'属性定义', own_field:'本条属性', draft:'整理草稿'};
  function draw() {
    let body = `<p>${material_count} 条物料 · ${list_count} 条基础资料</p>`;
    if (notice) body += `<p role="status">${esc(notice)}</p>`;
    if (move) body += '<p>这些记录将移到未分类，库存、位置和文件关联都会保留。</p>';
    if (preview.value_field_count) body += `<p>${preview.value_field_count} 处已填种类字段将保留为记录自己的属性。</p>`;
    let visible = [];
    if (blockers.length) {
      const list = catalogPage(blockers,state);
      visible = list.visible;
      const rows = visible.map((blocker,index) => `<div class="cat-choice-row">
        <span title="${esc(blocker.name)}">${esc(blocker.name)}</span><small>${esc(labels[blocker.kind]||'依赖')}</small>
        <button data-blocker="${index}">查看</button></div>`).join('');
      body += `<p>请先处理以下依赖，再移除种类。</p><div class="cat-rows">${rows}</div>${list.pager}`;
    }
    dialog('移除种类 · ' + preview.name, `<section class="body catalog-sheet removal-impact">${body}</section>`,
      '<button id="cancel">关闭</button>' + (blockers.length ? '' : `<button id="remove-kind-confirm" class="danger">${action}</button>`));
    $('#cancel').onclick = onCancel = hide;
    if (blockers.length) {
      bindCatalogPage(state,draw);
      $('#editor').querySelectorAll('[data-blocker]').forEach(button => {
        button.onclick = () => act(() => openRemovalDependency(visible[Number(button.dataset.blocker)]));
      });
      return;
    }
    $('#remove-kind-confirm').onclick = () => act(async () => {
      const request = {id, revision:preview.revision, mode:move ? 'move_to_unclassified' : 'if_empty'};
      if (move) request.item_revisions = preview.item_revisions;
      try {
        await api('/api/definitions/remove','POST',request);
      } catch (error) {
        if (error.status !== 409 && error.status !== 400) throw error;
        await previewKindRemoval(id,error.status === 409
          ? '记录已变动，请核对更新后的影响范围。' : error.message);
        return;
      }
      await completeSave();
    });
  }
  draw();
}

async function openRemovalDependency(blocker) {
  await refresh();
  const {kind,id} = blocker;
  if (kind === 'attribute' && db.attributes[id]) {
    hide(); navigate('attributes'); editAttribute(id);
  } else if (kind === 'own_field' && db.items[id]) {
    hide(); navigate(db.items[id].kind === 'material' ? 'items' : 'lists');
    detail = id; detailTab = 'values'; render();
  } else if (kind === 'draft' && db.drafts[id]) {
    hide(); editOrganization(copy(db.drafts[id]));
  } else {
    hide(); throw Error('这项依赖已变更，请重新查看种类的移除范围。');
  }
}
function catalogRowCount() {
  const height = Math.min(600, (window.innerHeight || 700) - 230);
  return Math.max(1, Math.floor((height - 170) / 36));
}

function catalogPage(rows, state) {
  const size = Math.max(1,catalogRowCount() - (state.reserveRows || 0));
  const pages = Math.max(1, Math.ceil(rows.length / size));
  state.page = Math.min(Math.max(state.page, 0), pages - 1);
  const start = state.page * size;
  const pager = `<div class="cat-pager"><span>${rows.length} 项</span>
    <button id="cat-prev" ${state.page === 0 ? 'disabled' : ''}>上一页</button>
    <span>${state.page + 1} / ${pages}</span>
    <button id="cat-next" ${state.page + 1 === pages ? 'disabled' : ''}>下一页</button></div>`;
  return { start, visible: rows.slice(start, start + size), pager };
}

window.addEventListener('resize', () => {
  if ($('#editor').open) $('#cat-prev')?.dispatchEvent(new Event('catalog-resize'));
});

function bindCatalogPage(state, draw) {
  const initialSize = catalogRowCount();
  $('#cat-prev').addEventListener('catalog-resize', () => {
    if (catalogRowCount() !== initialSize) draw();
  });
  $('#cat-prev').onclick = () => { state.page--; draw(); };
  $('#cat-next').onclick = () => { state.page++; draw(); };
  const search = $('#cat-search');
  if (!search) return;
  function applySearch() {
    if (state.query === search.value) return;
    state.query = search.value;
    state.page = 0;
    const caret = search.selectionStart;
    draw();
    const current = $('#cat-search');
    current.focus();
    if (caret != null) current.setSelectionRange(caret, caret);
  }
  search.oninput = event => { if (!event.isComposing) applySearch(); };
  search.oncompositionend = applySearch;
}

function catalogSearch(state, label) {
  return `<input id="cat-search" type="search" class="choice-search" aria-label="${label}"
    placeholder="${label}" value="${esc(state.query)}">`;
}

function catalogForm(title, step, content, actions) {
  dialog(title, `<section class="body catalog-sheet">
    <div class="cat-step">${esc(step)}</div>${content}
    <div id="cat-error" class="cat-error" role="alert"></div>
  </section>`, actions);
}

function catalogIssue(message, selector) {
  $('#cat-error').textContent = message;
  if (selector) $(selector)?.focus();
  return false;
}

function bindCatalogCancel(back = hide) {
  onCancel = () => cancelGuard(back);
  $('#cancel').onclick = onCancel;
}

function enumImportPreview(existing, text) {
  const seen = new Set(existing);
  const rows = [];
  let added = 0;
  for (const line of text.split(/\r\n|\r|\n/)) {
    const name = line.trim();
    if (!name) continue;
    const duplicate = seen.has(name);
    rows.push({name, duplicate});
    if (!duplicate) added++;
    seen.add(name);
  }
  return {rows, added, duplicates: rows.length - added};
}

function editAttribute(id, context = {}) {
  const draft = id ? copy(db.attributes[id]) : {
    id: '', name: context.name || '', kind: 'text', multiple: false, unit: '', target: '*', options: [], revision: 0
  };
  const title = context.onLocal ? '添加本条属性' : id ? '编辑属性' : '新建属性';
  const enumList = {query: '', page: 0};
  let pendingImport = '';
  const cancel = '<button id="cancel">取消</button>';
  const back = '<button id="cat-back">上一步</button>';
  const save = `<button id="save" class="primary">${context.onLocal ? '添加本条属性' : context.onSaved ? '保存属性并选用' : '保存属性'}</button>`;
  const used = new Map();
  if (id) {
    for (const item of all(db.items)) {
      const fields = itemFieldEntries(db, item).filter(e => e.field.attribute_id === id);
      const values = new Set(fields.flatMap(e => e.cells.map(cell => cell.value)));
      for (const value of values) {
        const owners = used.get(value) || [];
        owners.push(item.name);
        used.set(value, owners);
      }
    }
  }

  function showInvalidCandidate(index, message) {
    enumList.query = '';
    enumList.page = Math.floor(index / catalogRowCount());
    enumEditor();
    return catalogIssue(message, `[data-option-value="${index}"]`);
  }

  function saveAttribute() {
    return act(async () => {
      const payload = copy(draft);
      if (!payload.name.trim()) return catalogIssue('请填写属性名称。', '#a-name');
      if (payload.kind === 'option') {
        if (!payload.options.length) {
          enumEditor();
          return catalogIssue('请先添加候选值。', '#a-add-option');
        }
        const seen = new Set();
        for (const [index, value] of payload.options.entries()) {
          if (!value.trim()) return showInvalidCandidate(index, '请填写空白候选值，或将其移除。');
          if (Array.from(value).length > 100 || /\p{Cc}/u.test(value)) {
            return showInvalidCandidate(index, '候选名称需为 1～100 个字符，且不能包含控制字符。');
          }
          if (seen.has(value)) return showInvalidCandidate(index, '候选值重复：' + value);
          seen.add(value);
        }
      } else payload.options = [];
      if (payload.kind !== 'reference') payload.target = '';
      if (!['number', 'range'].includes(payload.kind)) payload.unit = '';
      if (context.onLocal) return context.onLocal(payload);
      const result = await api('/api/attributes', id ? 'PUT' : 'POST', payload);
      if (context.onSaved) {
        db.attributes[result.id] = result;
        returnToDraft(result.id, context.onSaved);
      } else await completeSave();
    });
  }

  function basic() {
    const enumType = draft.kind === 'option';
    const reference = draft.kind === 'reference';
    const hasUnit = ['number', 'range'].includes(draft.kind);
    const needsConfig = enumType || reference || hasUnit;
    const configName = enumType ? '候选值' : reference ? '可选记录范围' : '基准单位';
    let summary = '';
    if (enumType) {
      const sample = draft.options.slice(0, 3).map(esc).join('、');
      summary = `<section class="cat-summary"><strong>候选值 · ${draft.options.length} 项</strong>
        <p class="cat-truncate">${sample || '尚未添加候选值'}</p></section>`;
    } else if (needsConfig) {
      const value = hasUnit ? draft.unit : db.definitions[draft.target]?.name;
      summary = `<div class="cat-summary">${configName} · ${esc(value || (hasUnit ? '未设置' : '全部种类'))}</div>`;
    }
    const typeOptions = Object.entries(attributeTypes).map(([type, name]) =>
      `<option value="${type}" ${type === draft.kind ? 'selected' : ''}>${name}</option>`).join('');
    const body = `<div class="cat-metadata">
      <label>属性名称<input id="a-name" value="${esc(draft.name)}"></label>
      <label>类型<select id="a-type">${typeOptions}</select></label>
      <label class="inline"><input id="a-multi" type="checkbox" ${draft.multiple ? 'checked' : ''}>可填多项</label>
    </div>${summary}`;
    const configure = `<button id="a-config" class="${id ? '' : 'primary'}">${id ? '管理' : '下一步 · '}${configName}</button>`;
    catalogForm(title, id ? '基本信息' : needsConfig ? '1 / 2　基本信息' : '基本信息', body,
      cancel + (needsConfig ? configure : '') + (id || !needsConfig ? save : ''));
    function take() {
      draft.name = $('#a-name').value.trim();
      draft.kind = $('#a-type').value;
      draft.multiple = $('#a-multi').checked;
    }
    bindCatalogCancel(context.onBack);
    $('#a-type').onchange = () => { take(); editorDirty = true; basic(); $('#a-type').focus(); };
    if (needsConfig) $('#a-config').onclick = () => {
      take();
      if (!draft.name) return catalogIssue('请填写属性名称。', '#a-name');
      if (enumType) enumEditor(); else settings();
    };
    if ($('#save')) $('#save').onclick = () => { take(); return saveAttribute(); };
  }

  function settings() {
    const reference = draft.kind === 'reference';
    const label = reference ? '可选记录范围' : '基准单位';
    const targets = [{id: '*', name: '全部物料与基础资料'}, ...defs()];
    const targetOptions = targets.map(t =>
      `<option value="${esc(t.id)}" ${t.id === (draft.target || '*') ? 'selected' : ''}>${esc(t.caption || t.name)}</option>`).join('');
    const content = reference
      ? `<label>从哪些种类中选择<select id="a-target">${targetOptions}</select></label>`
      : `<label>基准单位<input id="a-unit" value="${esc(draft.unit)}" placeholder="例如 V、Ω"></label>`;
    catalogForm(title, `${draft.name}　·　${label}`, content, cancel + back + save);
    function take() {
      if (reference) draft.target = $('#a-target').value;
      else draft.unit = $('#a-unit').value.trim();
    }
    bindCatalogCancel(context.onBack);
    $('#cat-back').onclick = () => { take(); basic(); };
    $('#save').onclick = () => { take(); return saveAttribute(); };
  }

  function enumEditor() {
    const query = enumList.query.trim().toLocaleLowerCase();
    const matches = [];
    const firstUsedIndex = new Map();
    draft.options.forEach((value, index) => {
      if (used.has(value) && !firstUsedIndex.has(value)) firstUsedIndex.set(value, index);
      if (value.toLocaleLowerCase().includes(query)) matches.push(index);
    });
    const {visible, pager} = catalogPage(matches, enumList);
    const rows = visible.map(index => {
      const value = draft.options[index];
      const owners = firstUsedIndex.get(value) === index ? used.get(value) : null;
      const usage = owners ? `<small title="${esc(owners.slice(0, 3).join('、'))}">${owners.length} 个对象使用</small>` : '';
      return `<div class="cat-option-row">
        <input data-option-value="${index}" aria-label="候选值 ${index + 1}" value="${esc(value)}" ${owners ? 'readonly' : ''}>
        ${usage}<button data-option-remove="${index}" ${owners ? 'disabled' : ''}>移除</button>
      </div>`;
    }).join('');
    catalogForm(title, `${draft.name}　·　候选值　·　共 ${draft.options.length} 项`,
      `<div class="cat-tools">${catalogSearch(enumList, '搜索全部候选值')}
        <button id="a-add-option">添加一项</button><button id="a-bulk">批量添加</button></div>
        <div class="cat-rows">${rows || '<p class="muted">没有候选值</p>'}</div>${pager}`,
      cancel + back + save);
    function harvest() {
      document.querySelectorAll('[data-option-value]').forEach(input => {
        if (!input.readOnly) draft.options[Number(input.dataset.optionValue)] = input.value;
      });
    }
    bindCatalogCancel(context.onBack);
    bindCatalogPage(enumList, () => { harvest(); enumEditor(); });
    $('#cat-back').onclick = () => { harvest(); basic(); };
    $('#save').onclick = () => { harvest(); return saveAttribute(); };
    $('#a-add-option').onclick = () => {
      harvest();
      const index = draft.options.push('') - 1;
      enumList.query = '';
      enumList.page = Math.floor(index / catalogRowCount());
      editorDirty = true;
      enumEditor();
      document.querySelectorAll('[data-option-value]').forEach(input => {
        if (Number(input.dataset.optionValue) === index) input.focus();
      });
    };
    $('#a-bulk').onclick = () => { harvest(); bulkInput(pendingImport); };
    document.querySelectorAll('[data-option-remove]').forEach(button => {
      button.onclick = () => {
        harvest();
        draft.options.splice(Number(button.dataset.optionRemove), 1);
        editorDirty = true;
        enumEditor();
      };
    });
  }

  function bulkInput(text, page = 0) {
    const lines = text.split(/\r\n|\r|\n/);
    const size = 6;
    const pages = Math.ceil(lines.length / size);
    page = Math.min(page, pages - 1);
    const start = page * size;
    const part = lines.slice(start, start + size);
    const navigation = pages > 1 ? `<div class="cat-pager">
      <button id="import-prev" ${page === 0 ? 'disabled' : ''}>上一页</button>
      <span>${page + 1} / ${pages}</span><button id="import-next" ${page + 1 === pages ? 'disabled' : ''}>下一页</button></div>` : '';
    catalogForm(title, draft.name + '　·　批量添加',
      `<label>每行一个候选值<textarea id="a-import" wrap="off" placeholder="粘贴或输入多行名称">${esc(part.join('\n'))}</textarea></label>${navigation}`,
      '<button id="a-return">返回候选值</button><button id="a-preview" class="primary">预览</button>');
    const input = $('#a-import');
    function take() {
      return lines.slice(0, start).concat(input.value.split('\n'), lines.slice(start + part.length)).join('\n');
    }
    input.oninput = event => {
      if (event.isComposing || input.value.split('\n').length <= size) return;
      const caretLine = input.value.slice(0, input.selectionStart).split('\n').length - 1;
      bulkInput(take(), Math.floor((start + caretLine) / size));
    };
    if (pages > 1) {
      $('#import-prev').onclick = () => bulkInput(take(), page - 1);
      $('#import-next').onclick = () => bulkInput(take(), page + 1);
    }
    onCancel = () => { pendingImport = take(); enumEditor(); };
    $('#a-return').onclick = onCancel;
    $('#a-preview').onclick = () => {
      const value = take();
      const preview = enumImportPreview(draft.options, value);
      if (!preview.rows.length) return catalogIssue('请至少输入一项。', '#a-import');
      bulkReview(value, preview, {page: 0});
    };
    $('#a-import').focus();
  }

  function bulkReview(text, preview, list) {
    const {visible, pager} = catalogPage(preview.rows, list);
    const rows = visible.map(row => `<div class="cat-preview-row"><span>${esc(row.name)}</span>
      <small>${row.duplicate ? '重复，跳过' : '待添加'}</small></div>`).join('');
    catalogForm(title, `批量预览　·　新增 ${preview.added} 项，重复 ${preview.duplicates} 项`,
      `<div class="cat-rows">${rows}</div>${pager}`,
      `<button id="cat-back">返回输入</button><button id="a-import-apply" class="primary" ${preview.added ? '' : 'disabled'}>
        添加 ${preview.added} 项到草稿</button>`);
    onCancel = () => bulkInput(text);
    $('#cat-back').onclick = onCancel;
    bindCatalogPage(list, () => bulkReview(text, preview, list));
    $('#a-import-apply').onclick = () => {
      for (const row of preview.rows) if (!row.duplicate) draft.options.push(row.name);
      editorDirty = true;
      pendingImport = '';
      enumList.query = '';
      enumList.page = 0;
      enumEditor();
    };
  }
  basic();
}

function editDefinition(id, context = {}) {
  const original = id && db.definitions[id];
  const draft = original ? {
    id, name: original.name, fields: copy(original.bindings), revision: original.revision
  } : {
    id: '', name: '', fields: [], revision: 0
  };
  const search = {query: '', page: 0};
  const rules = {page: 0};
  const title = id ? '编辑种类' : '新建种类';
  const cancel = '<button id="cancel">取消</button>';
  const back = '<button id="cat-back">上一步</button>';
  const save = `<button id="save" class="primary">${context.chooseFields ? '保存并返回整理' : context.onSaved ? '保存种类并选用' : '保存种类'}</button>`;

  function persist() {
    return act(async () => {
      const result = await api('/api/definitions', id ? 'PUT' : 'POST', draft);
      if (context.onSaved) {
        const bindings = result.fields;
        db.definitions[result.id] = {
          ...result, bindings,
          fields: bindings.map(b => boundField(db.attributes,b))
        };
        returnToDraft(result.id, context.onSaved);
      } else await completeSave();
    });
  }
  function basic() {
    const fields = draft.fields.map(b => b.label || db.attributes[b.attribute_id].name);
    const body = `<label>种类名称<input id="d-name" value="${esc(draft.name)}"></label>
      ${fields.length ? `<div class="cat-summary cat-truncate">已选 ${fields.length} 项 · ${fields.slice(0, 3).map(esc).join('、')}</div>` : ''}`;
    catalogForm(title, id ? '种类名称' : '1 / 2　种类名称', body,
      cancel + `<button id="d-next" class="${id ? '' : 'primary'}">${id ? '选用属性' : '下一步 · 选用属性'}</button>` +
      (id ? '<button id="d-rules">字段设置</button>' + save : ''));
    function take() {
      draft.name = $('#d-name').value.trim();
      if (!draft.name) return catalogIssue('请填写种类名称。', '#d-name');
      return true;
    }
    bindCatalogCancel(context.onBack);
    $('#d-next').onclick = () => { if (take()) choose(); };
    if (id) {
      $('#d-rules').onclick = () => { if (take()) configure(); };
      $('#save').onclick = () => { if (take()) return persist(); };
    }
  }

  function choose() {
    const query = search.query.trim().toLocaleLowerCase();
    const matches = all(db.attributes)
      .filter(attribute => (!attribute.status || attribute.status === 'active') && attributeCaption(attribute).toLocaleLowerCase().includes(query))
      .sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
    const {visible, pager} = catalogPage(matches, search);
    const rows = visible.map(attribute => {
      const count = draft.fields.filter(b => b.attribute_id === attribute.id).length;
      return `<div class="cat-choice-row">
        <span title="${esc(attributeCaption(attribute))}">${esc(attribute.name)}</span>
        <small>${esc(attributeTypes[attribute.kind])}${count ? ' · 已用 '+count+' 次' : ''}</small>
        <button data-pick-attr="${esc(attribute.id)}">${count ? '再次使用' : '选用'}</button></div>`;
    }).join('');
    catalogForm(title, `${draft.name}　·　${id ? '选用属性' : '2 / 2　选用属性'}`,
      `<div class="cat-tools">${catalogSearch(search, '搜索属性名称、类型或编号')}
      <span id="d-count">已选 ${draft.fields.length} 项</span><button id="d-new-attribute">新建属性</button></div>
      <div class="cat-rows">${rows || '<p class="muted">没有匹配属性</p>'}</div>${pager}`,
      cancel + back + '<button id="d-rules">字段设置</button>' + save);
    bindCatalogCancel(context.onBack);
    bindCatalogPage(search, choose);
    $('#cat-back').onclick = basic;
    $('#d-rules').onclick = configure;
    $('#save').onclick = persist;
    function addField(attributeId) {
      const repeated = draft.fields.some(b => b.attribute_id === attributeId);
      draft.fields.push({binding_id:makeId(), attribute_id:attributeId, label:'', required:false, visible:true});
      editorDirty = true;
      if (repeated) {
        const index = draft.fields.length - 1;
        rules.page = Math.floor(index / catalogRowCount());
        configure();
        $(`[data-binding-label="${index}"]`).focus();
      } else choose();
    }
    document.querySelectorAll('[data-pick-attr]').forEach(button => {
      button.onclick = () => addField(button.dataset.pickAttr);
    });
    $('#d-new-attribute').onclick = () => {
      const dirty = editorDirty;
      editorDirty = false;
      editAttribute(undefined, {
        name: search.query.trim(),
        onSaved(attributeId) {
          addField(attributeId);
        },
        onBack() { editorDirty = dirty; choose(); }
      });
    };
  }

  function configure() {
    const {start, visible, pager} = catalogPage(draft.fields, rules);
    const rows = visible.map((binding, localIndex) => {
      const index = start + localIndex;
      const name = esc(db.attributes[binding.attribute_id].name);
      const used = original && all(db.items).filter(i => i.definition_id === id && i.values[binding.binding_id]?.length).length;
      return `<div class="cat-rule-row">
        <label class="cat-field-name"><span title="${name}">${name}</span>
        <input data-binding-label="${index}" aria-label="${name}的字段名称" placeholder="${name}" value="${esc(binding.label)}"></label>
        <label class="inline"><input type="checkbox" data-binding-required="${index}" ${binding.required ? 'checked' : ''}>必填</label>
        <label class="inline"><input type="checkbox" data-binding-visible="${index}" ${binding.visible ? 'checked' : ''}>列表中显示</label>
        <button data-binding-up="${index}" aria-label="上移 ${name}" ${index === 0 ? 'disabled' : ''}>↑</button>
        <button data-binding-down="${index}" aria-label="下移 ${name}" ${index + 1 === draft.fields.length ? 'disabled' : ''}>↓</button>
        <span><button data-toggle-field="${index}" title="${used || 0} 条记录有值">${binding.retired ? '恢复' : '停用'}</button>
        ${used ? '' : '<button data-binding-remove="'+index+'">移除</button>'}</span>
      </div>`;
    }).join('');
    catalogForm(title, `${draft.name}　·　字段设置`,
      `<div class="cat-rows">${rows || '<p class="muted">该种类暂不设属性，可直接保存。</p>'}</div>${pager}`, cancel + back + save);
    bindCatalogCancel(context.onBack);
    bindCatalogPage(rules, configure);
    $('#cat-back').onclick = choose;
    $('#save').onclick = persist;
    document.querySelectorAll('[data-binding-label]').forEach(input => {
      input.oninput = () => { draft.fields[Number(input.dataset.bindingLabel)].label = input.value.trim(); };
    });
    document.querySelectorAll('[data-toggle-field]').forEach(button => {
      button.onclick = () => {
        const field = draft.fields[Number(button.dataset.toggleField)];
        const records = all(db.items).filter(i => i.definition_id === id);
        const filled = records.filter(i => i.values[field.binding_id]?.length).length;
        const restoring = field.retired;
        const needsValue = restoring && field.required && filled < records.length;
        const action = restoring ? '恢复字段' : '停用字段';
        const title = field.label || db.attributes[field.attribute_id].name;
        catalogForm(action+' · '+title, draft.name+' · '+filled+' 条已填，'+(records.length-filled)+' 条未填',
          '<p>'+(restoring ? (needsValue?'已有记录缺值。可以先恢复为可选字段，补齐后再设为必填。':'恢复后可以继续填写。') :
            '已填值保留在详情中。新录入和选型查询将跳过此字段。')+'</p>',
          '<button id="rule-back">返回</button><button id="rule-change">'+(needsValue?'恢复为可选字段':action)+'</button>');
        $('#rule-back').onclick = onCancel = configure;
        $('#rule-change').onclick = () => {
          field.retired = !restoring;
          if (needsValue) field.required = false;
          editorDirty = true;
          configure();
        };
      };
    });
    document.querySelectorAll('[data-binding-remove]').forEach(button => {
      button.onclick = () => { draft.fields.splice(Number(button.dataset.bindingRemove),1); editorDirty = true; configure(); };
    });
    for (const flag of ['required', 'visible']) {
      document.querySelectorAll('[data-binding-' + flag + ']').forEach(input => {
        input.onchange = () => {
          const key = flag === 'required' ? 'bindingRequired' : 'bindingVisible';
          draft.fields[Number(input.dataset[key])][flag] = input.checked;
          editorDirty = true;
        };
      });
    }
    for (const direction of ['up', 'down']) {
      document.querySelectorAll('[data-binding-' + direction + ']').forEach(button => {
        button.onclick = () => {
          const index = Number(direction === 'up' ? button.dataset.bindingUp : button.dataset.bindingDown);
          const next = index + (direction === 'up' ? -1 : 1);
          [draft.fields[index], draft.fields[next]] = [draft.fields[next], draft.fields[index]];
          rules.page = Math.floor(next / catalogRowCount());
          editorDirty = true;
          configure();
        };
      });
    }
  }
  if (original && context.fieldId) {
    const index=draft.fields.findIndex(b=>(b.binding_id || b.attribute_id)===context.fieldId);
    rules.page=Math.floor(Math.max(0,index)/catalogRowCount());
    configure();
    $(`[data-binding-label="${index}"]`)?.focus();
  } else if (original && context.chooseFields) choose();
  else basic();
}

function cellDisplay(f,c){if(f.kind==='file')return db.files[c.value]?.title||'文件不可用';if(f.kind==='range'){const v=c.value;return `${v.min??'不限'} ～ ${v.max??'不限'}${f.unit?' '+f.unit:''}`}return valueText(f,c)}
function comparable(f,c){if(!c)return null;if(f.kind==='number')return c.value;if(f.kind==='range')return c.value.min??c.value.max;if(f.kind==='boolean')return Number(c.value);if(f.kind==='reference')return db.items[c.value]?.name||'';return String(c.value)}
function matchesCatalog(i){const q=catalogFilter;if(!q.attribute)return true;const a=catalogField(i.definition_id,q.attribute);if(!a||a.retired)return true;return (i.values[q.attribute]||[]).some(c=>{if(q.text&&!cellDisplay(a,c).toLowerCase().includes(q.text.toLowerCase()))return false;if(q.min!==''||q.max!==''){if(a.kind!=='number')return false;const n=c.value;if(q.min!==''&&n<Number(q.min)||q.max!==''&&n>Number(q.max))return false}return true})}
function viewCells(itemId, attrId, scope='category') {
  const i=db.items[itemId];
  const entry=itemFieldEntries(db,i).find(e=>e.scope===scope && e.field.id===attrId);
  if(!entry)return;
  const {field:a,cells}=entry;
  let p=0;const pages=cells.flatMap(c=>{const text=cellDisplay(a,c);return textPages(text).map(t=>({text:t,ref:a.kind==='reference'?c.value:null,file:a.kind==='file'?c.value:null}))});function draw(){const v=pages[p];dialog(a.name+' · '+i.name,`<div class="body"><p class="read-value">${esc(v?.text||'未填写')}</p>${v?.ref?'<button id="open-reference">打开关联对象资料</button>':''}${v?.file?'<button id="open-file">下载文件</button>':''}</div>`,`<button id="vp" ${p===0?'disabled':''}>上一项</button><span>${p+1} / ${Math.max(1,pages.length)}</span><button id="vn" ${p+1>=pages.length?'disabled':''}>下一项</button><button id="close">关闭</button>`);onCancel=hide;$('#close').onclick=hide;$('#vp').onclick=()=>{p--;draw()};$('#vn').onclick=()=>{p++;draw()};if($('#open-file'))$('#open-file').onclick=()=>act(()=>downloadFile(v.file));if($('#open-reference'))$('#open-reference').onclick=()=>{hide();detail=v.ref;detailTab='values';page=0;render()}}draw()}
function filterCatalog(){const fields=db.definitions[selected]?.fields.filter(f=>!f.retired)||[];const d=copy(catalogFilter);function draw(){dialog('按种类属性筛选和排序',`<div class="body"><div class="formgrid"><label>筛选属性<select id="c-attr">${options(fields,d.attribute,'不筛选')}</select></label><label>包含文字 / 引用名称<input id="c-text" value="${esc(d.text)}"></label><label>数值下限（仅数值属性）<input id="c-min" type="number" step="any" value="${esc(d.min)}"></label><label>数值上限（仅数值属性）<input id="c-max" type="number" step="any" value="${esc(d.max)}"></label><label>排序属性<select id="c-sort">${options(fields,d.sort,'按名称')}</select></label><label>方向<select id="c-direction"><option value="asc">升序</option><option value="desc" ${d.direction==='desc'?'selected':''}>降序</option></select></label></div><p class="muted">多值属性按第一项排序；缺失值始终置后。筛选条件需由同一项值满足。</p></div>`,'<button id="c-clear">清除</button><button id="cancel">取消</button><button id="c-apply" class="primary">应用</button>');onCancel=hide;$('#cancel').onclick=hide;const syncFilter=()=>{const numeric=catalogField(selected,$('#c-attr').value)?.kind==='number';$('#c-text').disabled=!$('#c-attr').value;for(const selector of ['#c-min','#c-max']){$(selector).disabled=!numeric;if(!numeric)$(selector).value=''}};$('#c-attr').onchange=syncFilter;syncFilter();$('#c-clear').onclick=()=>{catalogFilter={attribute:'',text:'',min:'',max:'',sort:'',direction:'asc'};hide();page=0;render()};$('#c-apply').onclick=()=>act(async()=>{const q={attribute:$('#c-attr').value,text:$('#c-attr').value?$('#c-text').value:'',min:$('#c-min').value,max:$('#c-max').value,sort:$('#c-sort').value,direction:$('#c-direction').value};if((q.min!==''||q.max!=='')&&catalogField(selected,q.attribute)?.kind!=='number')throw Error('数值上下限需要选择数值属性');if(q.min!==''&&q.max!==''&&Number(q.min)>Number(q.max))throw Error('下限不能大于上限');catalogFilter=q;hide();page=0;render()})}draw()}
function unitEditor(f,idx){if(!['Ω','F','H','V','A','W','m','Hz','s','g','N','Pa','J'].includes(f.unit))return `<span class="muted">${esc(f.unit)}</span>`;return `<select data-scale="${idx}" aria-label="输入单位">${[[1e-12,'p'],[1e-9,'n'],[1e-6,'µ'],[1e-3,'m'],[1,''],[1e3,'k'],[1e6,'M'],[1e9,'G']].map(([n,p])=>`<option value="${n}" ${n===1?'selected':''}>${p}${esc(f.unit)}</option>`).join('')}</select>`}
function cellEditor(f,cell,idx){if(f.kind==='file')return `<select data-searchable data-cell="${idx}">${options(all(db.files).map(f=>({...f,name:f.title+' · '+f.id.slice(0,8)})),cell.value)}</select>`;if(f.kind==='reference'){const targets=all(db.items).filter(x=>f.target==='*'||x.definition_id===f.target);return `<select data-searchable data-cell="${idx}">${options(targets.map(x=>({...x,name:x.name+' · '+x.id.slice(0,8)})),cell.value)}</select>`}if(f.kind==='option'||f.kind==='boolean'){const list=f.kind==='boolean'?[[true,'是'],[false,'否']]:f.options.map(x=>[x,x]);return `<select ${f.kind==='option'?'data-searchable':''} data-cell="${idx}"><option value="">未填写</option>${list.map(([v,n])=>`<option value="${esc(v)}" ${v===cell.value?'selected':''}>${esc(n)}</option>`).join('')}</select>`}if(f.kind==='range')return `<div class="cell-number"><input data-cell="${idx}" type="number" step="any" value="${esc(cell.value?.min??'')}" placeholder="下限" aria-label="下限"><span>～</span><input data-range-max="${idx}" type="number" step="any" value="${esc(cell.value?.max??'')}" placeholder="上限" aria-label="上限">${unitEditor(f,idx)}</div>`;const input=`<input data-cell="${idx}" type="${f.kind==='number'?'number':f.kind==='date'?'date':f.kind==='url'?'url':'text'}" ${f.kind==='number'?'step="any"':''} value="${esc(cell.value??'')}">`;return f.kind==='number'?`<div class="cell-number">${input}${unitEditor(f,idx)}</div>`:input}
function collectCell(f,input,idx){if(input.validity?.badInput)throw Error('请输入有效数值');const raw=input.value,role=$(`[data-role="${idx}"]`)?.value||'',scale=Number($(`[data-scale="${idx}"]`)?.value||1);let value;if(f.kind==='range'){const maxInput=$(`[data-range-max="${idx}"]`);if(maxInput.validity?.badInput)throw Error('请输入有效的范围上限');const max=maxInput.value;value=raw===''&&max===''?null:{...(raw!==''?{min:Number(raw)*scale}:{}),...(max!==''?{max:Number(max)*scale}:{})}}else value=raw===''?null:f.kind==='number'?Number(raw)*scale:f.kind==='boolean'?raw==='true':raw;if(f.kind==='number'&&value!==null&&!Number.isFinite(value))throw Error('数值超出支持范围');if(f.kind==='range'&&value&&Object.values(value).some(n=>!Number.isFinite(n)))throw Error('范围数值超出支持范围');return {value,role}}

function textPages(text){const result=[];let page='',lines=1;for(const char of String(text)){page+=char;if(char==='\n')lines++;if(page.length>=250||lines>=10){result.push(page);page='';lines=1}}if(page||!result.length)result.push(page);return result}

function editColumns(id){
  const kind=db.definitions[id],draft={id:kind.id,name:kind.name,fields:copy(kind.bindings),revision:kind.revision};let p=0;
  const columns=draft.fields.map((binding,index)=>({binding,index})).filter(({binding})=>!binding.retired);
  function take(){document.querySelectorAll('[data-column]').forEach(input=>draft.fields[Number(input.dataset.column)].visible=input.checked)}
  function draw(){
    dialog('设置表格列 · '+kind.name,`<div class="body"><p class="muted">设置此种类列表的属性列，所有访问设备共用。不会修改必填规则或移除属性。</p>${columns.slice(p*4,p*4+4).map(({binding:b,index})=>`<label class="inline"><input type="checkbox" data-column="${index}" ${b.visible?'checked':''}>${esc(b.label || db.attributes[b.attribute_id].name)}</label>`).join('')}<div class="subpager"><button id="columns-prev" ${p===0?'disabled':''}>上一页</button><span>${p+1} / ${Math.max(1,Math.ceil(columns.length/4))}</span><button id="columns-next" ${(p+1)*4>=columns.length?'disabled':''}>下一页</button></div></div>`,'<button id="cancel">取消</button><button id="save" class="primary">保存列设置</button>');
    onCancel=()=>cancelGuard();$('#cancel').onclick=onCancel;$('#columns-prev').onclick=()=>{take();p--;draw()};$('#columns-next').onclick=()=>{take();p++;draw()};$('#save').onclick=()=>act(async()=>{take();await api('/api/definitions','PUT',draft);await completeSave()});
  }draw();
}

function catalogCreateLabel(kind) {
  const name = db.definitions[selected]?.name;
  return '新建' + (name || (kind === 'material' ? '物料' : '基础资料'));
}

function catalogEmptyState(kind) {
  const hasFilter = search || catalogFilter.attribute || (kind === 'material' && quantityFilter);
  if (hasFilter) return empty('没有符合条件的记录', btn('清除筛选', 'reset-list-filter'));
  const name = db.definitions[selected]?.name || (kind === 'material' ? '物料' : '基础资料');
  return empty('还没有' + esc(name), btn(esc(catalogCreateLabel(kind)), 'new-item', '', true));
}
