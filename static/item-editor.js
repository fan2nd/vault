'use strict';

function editItem(id, context = {}) {
  const old = id ? db.items[id] : null;
  const target = context.definitionId;
  const anyKind = target === '*';
  const kind = old?.kind || context.kind || (view === 'lists' ? 'list' : 'material');
  function kinds() {
    if (old) return [db.definitions[old.definition_id]].filter(Boolean);
    if (target && !anyKind) return [db.definitions[target]];
    return defs();
  }
  const initialKind = anyKind ? '' : target || selected;
  const draft = itemPayload(old || {name: context.name || '', kind, definition_id: kinds().find(d => d.id === initialKind)?.id || ''});
  const stock = Object.entries(draft.quantities).map(([place, n]) => ({place, n}));
  const pickerStates = new Map();
  const valuesByKind = new Map();
  // Only committed objects are selectable. In-progress drafts have distinct identities
  // even when the user gives two organizations the same name.
  const task = {key: id || Symbol('item draft'), draft};
  const parents = context.parents || [];
  const chain = [...parents, task];
  const labels = {basic:'基本信息', values:'属性值', stock:'位置与数量', review:'核对'};
  const valuePageSize = 4;
  const stockPageSize = 3;
  let fieldPage = 0, stockPage = 0, reviewPage = 0, attachAfterSave = false;
  let step = 'basic', furthest = 0;
  const definition = () => db.definitions[draft.definition_id];
  const categoryFields = () => definition()?.fields.filter(f => !f.retired) || [];
  const isMaterial = () => kind === 'material';
  function fields() {
    const shared = isMaterial() ? Object.keys(db.public_fields || {}).map(key => ({
      ...db.attributes[key], id: 'public:'+key, key, source:'公共属性'
    })) : [];
    const own = draft.own_fields.map(entry => ({
      ...(db.attributes[entry.attribute.id] || entry.attribute),
      id:'own:'+entry.id, name:entry.name, entry, source:'本条属性'
    }));
    return [...categoryFields(), ...shared, ...own];
  }
  const usesStock = () => isMaterial() && !draft.container;
  function steps() {
    return ['basic', ...(fields().length ? ['values'] : []), ...(usesStock() ? ['stock'] : []), ...(!id ? ['review'] : [])];
  }
  function changeStep(next) {
    step = next;
    furthest = Math.max(furthest, steps().indexOf(step));
    draw();
  }
  function definedCells(field) {
    const cells = field.entry ? field.entry.values : field.key ? draft.public_values[field.key] : draft.values[field.id];
    return (cells || []).filter(c => c.value != null && c.value !== '');
  }
  function setCells(field, cells) {
    if (field.entry) field.entry.values = cells;
    else {
      const values = field.key ? draft.public_values : draft.values;
      const key = field.key || field.id;
      if (cells.length) values[key] = cells;
      else delete values[key];
    }
  }
  function correspondingField(source, targetFields) {
    const matches = targetFields.filter(f => f.attribute_id === source.attribute_id && f.name === source.name);
    return matches.length === 1 ? matches[0] : null;
  }
  function switchKind(next) {
    const previous = categoryFields();
    const previousValues = draft.values;
    valuesByKind.set(draft.definition_id, previousValues);
    draft.definition_id = next;
    draft.values = valuesByKind.get(next) || {};
    for (const field of categoryFields()) {
      const source = correspondingField(field, previous);
      if (source && correspondingField(source,categoryFields()) && previousValues[source.id] !== undefined) {
        draft.values[field.id] = copy(previousValues[source.id]);
      }
    }
    fieldPage = 0;
    furthest = 0;
    pickerStates.clear();
    if (!isMaterial()) draft.container = false;
  }
  function warn(text, focus) {
    const error = $('#i-error');
    if (error) error.textContent = text;
    focus?.focus();
    return false;
  }
  function pageNav(p, count, size, what) {
    const pages = Math.max(1, Math.ceil(count / size));
    if (pages === 1) return '';
    return `<div class="subpager"><small>${what} · ${count} 项</small><button id="i-page-prev" ${p === 0 ? 'disabled' : ''}>上一页</button><span>${p+1} / ${pages}</span><button id="i-page-next" ${p+1 >= pages ? 'disabled' : ''}>下一页</button></div>`;
  }
  function bindPages(change) {
    if (!$('#i-page-prev')) return;
    $('#i-page-prev').onclick = () => {if (capture()) {change(-1); draw()}};
    $('#i-page-next').onclick = () => {if (capture()) {change(1); draw()}};
  }
  function optionList() {
    const prompt = target && !anyKind ? '' : '<option value="">未分类</option>';
    return prompt + kinds().map(d => `<option value="${esc(d.id)}" ${d.id === draft.definition_id ? 'selected' : ''}>${esc(d.caption || d.name)}</option>`).join('');
  }
  function basicBody() {
    return `<div class="formgrid item-basics">
      <label>所属种类<div class="inline"><select id="i-def" ${id || (target && !anyKind) ? 'disabled' : ''}>${optionList()}</select>${!id && (!target || anyKind) ? '<button id="i-new-kind">新建种类</button>' : ''}</div></label>
      <label>名称<input id="i-name" maxlength="200" value="${esc(draft.name)}"></label>
      <label>型号<input id="i-model" maxlength="200" value="${esc(draft.model)}"></label>
      ${isMaterial() ? `<label>计量单位<input id="i-unit" maxlength="30" value="${esc(draft.unit)}"></label>
        <label class="inline wide"><input id="i-container" type="checkbox" ${draft.container ? 'checked' : ''}>收纳盒型号（按盒子个数计数）</label>` : ''}
      <label class="wide">备注<input id="i-notes" maxlength="2000" value="${esc(draft.notes)}"></label>
    </div><div class="inline item-secondary-actions">
      ${isMaterial() ? `<button id="i-references">资料引用（${draft.references.length}）</button>` : ''}
      <button id="i-add-own">添加本条属性</button>
    </div>${excludedNotice()}`;
  }
  function excludedNotice() {
    const lost = [];
    for (const [kindId,values] of valuesByKind) {
      if (kindId === draft.definition_id) continue;
      for (const f of db.definitions[kindId]?.fields || []) {
        if (values[f.id]?.length && !correspondingField(f,categoryFields())) lost.push(f.name);
      }
    }
    if (!lost.length) return '';
    const text = lost.join('、');
    return `<p class="item-excluded truncate" title="${esc(text)}">以下 ${lost.length} 个属性仅保留在原种类草稿：${esc(text)}</p>`;
  }
  function basicCapture() {
    draft.name = $('#i-name').value.trim();
    draft.model = $('#i-model').value.trim();
    draft.notes = $('#i-notes').value;
    if ($('#i-unit')) draft.unit = $('#i-unit').value.trim() || '个';
    if ($('#i-container')) draft.container = $('#i-container').checked;
    const next = $('#i-def').value;
    if (next !== draft.definition_id) switchKind(next);
  }
  function fieldSummary(f) {
    const cells = definedCells(f);
    if (!cells.length) return (['option','reference','file'].includes(f.kind) ? '选择' : '填写') + f.name;
    const first = cellDisplay(f,cells[0]);
    return cells.length === 1 ? first : `${first} 等 ${cells.length} 项`;
  }
  function valueBody() {
    const rows = fields().slice(fieldPage * valuePageSize, (fieldPage+1) * valuePageSize).map((f,n) => {
      const name = `${esc(f.name)}${f.required ? ' *' : ''}`;
      const caption = `<span class="item-field-caption truncate" title="${name}">${name}${f.source ? `<small>${f.source}</small>` : ''}</span>`;
      let row;
      if (f.multiple || ['option','reference','file'].includes(f.kind)) {
        row = `<div class="item-field">${caption}<button data-pick-field="${esc(f.id)}" class="item-select" title="${esc(fieldSummary(f))}">${esc(fieldSummary(f))}</button></div>`;
      } else {
        const cell = definedCells(f)[0] || {value:null,role:''};
        row = `<label class="item-field">${caption}${cellEditor(f,cell,n)}</label>`;
      }
      return f.entry ? `<div class="item-own-row">${row}<button data-own-edit="${esc(f.entry.id)}" aria-label="设置${name}">设置</button></div>` : row;
    }).join('');
    return `<div class="item-fields">${rows}</div><div><button id="i-add-own">添加本条属性</button></div>${pageNav(fieldPage,fields().length,valuePageSize,'属性')}`;
  }
  function readCell(f, input, index) {
    if (input.validity?.typeMismatch) throw Error('请输入有效的网址');
    const cell = collectCell(f,input,index);
    if (f.kind === 'range' && cell.value?.min > cell.value?.max) throw Error('下限不能大于上限');
    return cell;
  }
  function valuesCapture() {
    for (const input of document.querySelectorAll('[data-cell]')) {
      const n = Number(input.dataset.cell), f = fields()[fieldPage*valuePageSize+n];
      try {
        const cell = readCell(f,input,n);
        setCells(f,cell.value != null && cell.value !== '' ? [cell] : []);
      } catch(e) { return warn(f.name + '：' + e.message, input) }
    }
    return true;
  }
  function stockBody() {
    const first = stockPage*stockPageSize;
    const rows = stock.slice(first,first+stockPageSize).map((r,n) =>
      `<tr><td title="${esc(db.places[r.place]?.path)}">${esc(db.places[r.place]?.path)}</td>
       <td><input data-q="${first+n}" aria-label="实际数量" type="number" min="0" step="1" value="${esc(r.n)}"></td>
       <td><button data-q-remove="${first+n}">移除</button></td></tr>`).join('');
    const taken = new Set(stock.map(r => r.place));
    const places = all(db.places).filter(p => !taken.has(p.id)).map(p => ({id:p.id,name:p.path}));
    return `<div class="inline item-place-select"><select id="q-place" aria-label="存放位置">${options(places,'','添加已有位置…')}</select><button id="i-new-place">新建收纳位置</button></div>
      <table class="item-stock"><colgroup><col><col style="width:140px"><col style="width:80px"></colgroup>
      <thead><tr><th>位置</th><th>数量 / ${esc(draft.unit)}</th><th></th></tr></thead><tbody>${rows}</tbody></table>
      ${stock.length ? '' : '<p class="muted">尚无存放位置，总数量为 0。</p>'}${pageNav(stockPage,stock.length,stockPageSize,'位置')}`;
  }
  function capture(omitStockIndex = -1) {
    if (step === 'basic') basicCapture();
    if (step === 'values') return valuesCapture();
    if (step === 'stock') {
      for (const input of document.querySelectorAll('[data-q]')) {
        if (Number(input.dataset.q) === omitStockIndex) continue;
        if (input.validity?.badInput) return warn('请输入有效数量',input);
        stock[Number(input.dataset.q)].n = input.value;
      }
    }
    return true;
  }
  function validateBasic() {
    if (!draft.name) {
      changeStep('basic');
      return warn('请填写名称',$('#i-name'));
    }
    if (!usesStock() && stock.length) {
      changeStep('basic');
      return warn('草稿内仍有存放数量，请切回普通物料并移除这些位置。',$('#i-container'));
    }
    return true;
  }
  function validateFields() {
    const missing = fields().findIndex(f => f.required && !definedCells(f).length);
    if (missing === -1) return true;
    fieldPage = Math.floor(missing/valuePageSize);
    changeStep('values');
    const input = document.querySelector(`[data-pick-field="${fields()[missing].id}"]`) ||
      document.querySelector(`[data-cell="${missing%valuePageSize}"]`);
    return warn('请填写' + fields()[missing].name,input);
  }
  function validateStock() {
    const invalid = stock.findIndex(r => String(r.n).trim() === '' || !Number.isSafeInteger(Number(r.n)) ||
      Number(r.n) < 0 || Number(r.n) > 1e9);
    if (invalid === -1) return true;
    stockPage = Math.floor(invalid/stockPageSize);
    changeStep('stock');
    return warn('数量请输入 0～1,000,000,000 的整数。',document.querySelector(`[data-q="${invalid}"]`));
  }
  function buildPayload() {
    const payload = itemPayload(draft);
    payload.values = Object.fromEntries(categoryFields().map(f => [f.id,definedCells(f)]).filter(([,cells]) => cells.length));
    for (const f of definition()?.fields || []) {
      if (f.retired && old?.values[f.id]) payload.values[f.id] = copy(old.values[f.id]);
    }
    payload.quantities = Object.fromEntries(stock.map(r => [r.place,Number(r.n)]));
    return payload;
  }
  function reviewRows() {
    const rows = [{label:'名称',value:draft.name,step:'basic'}, {label:'种类',value:definition()?.name || '未分类',step:'basic'}];
    if (draft.model) rows.push({label:'型号',value:draft.model,step:'basic'});
    if (draft.notes) rows.push({label:'备注',value:draft.notes,step:'basic'});
    for (const [index,f] of fields().entries()) {
      for (const cell of definedCells(f)) rows.push({label:f.name,value:cellDisplay(f,cell),step:'values',index});
    }
    if (isMaterial()) draft.references.forEach(id => rows.push({label:'资料引用',value:db.items[id]?.name || id,step:'basic'}));
    if (usesStock()) {
      rows.push({label:'库存合计',value:stock.reduce((sum,r) => sum+Number(r.n),0)+' '+draft.unit,step:'stock'});
      stock.forEach((r,index) => rows.push({label:db.places[r.place]?.path,value:r.n+' '+draft.unit,step:'stock',index}));
    }
    if (draft.container) rows.push({label:'库存',value:'按已登记的盒子计数',step:'basic'});
    return rows;
  }
  function reviewBody() {
    const rows = reviewRows();
    reviewPage = Math.min(reviewPage,Math.floor((rows.length-1)/5));
    const body = rows.slice(reviewPage*5,reviewPage*5+5).map((r,n) =>
      `<div class="item-review-row"><span class="truncate" title="${esc(r.label)}">${esc(r.label)}</span><span class="truncate" title="${esc(r.value)}">${esc(r.value)}</span><button data-review-row="${reviewPage*5+n}" class="link">修改</button></div>`).join('');
    const fileAction = context.onSaved ? '' : `<label class="inline"><input id="i-attach-after" type="checkbox" ${attachAfterSave ? 'checked' : ''}>保存后关联资料文件</label>`;
    return `<div>${body}</div>${excludedNotice()}${fileAction}${pageNav(reviewPage,rows.length,5,'核对内容')}`;
  }
  function childContext() {
    const original = editorDirty;
    editorDirty = false;
    return {
      onBack: () => {editorDirty = original; draw()},
      onReturn: () => {editorDirty = true; draw()}
    };
  }
  function newKind() {
    if (!capture()) return;
    const child = childContext();
    editDefinition(undefined,{onBack:child.onBack,onSaved:newId => {
      switchKind(newId);
      child.onReturn();
    }});
  }
  function addOwnField() {
    if (!capture()) return;
    const child = childContext();
    function add(attribute, name) {
      const entry = {id:makeId(), name:name || attribute.name, attribute:copy(attribute), values:[]};
      draft.own_fields.push(entry);
      fieldPage = Math.floor((fields().length-1)/valuePageSize);
      editorDirty = true;
      changeStep('values');
    }
    function choose() {
      const available = all(db.attributes).filter(a => !a.status || a.status === 'active');
      dialog('添加本条属性', `<div class="body formgrid">
        <label class="wide">属性库<select id="i-own-attribute" data-searchable>${options(available.map(a => ({id:a.id,name:attributeCaption(a)})), '', '选择已有属性')}</select></label>
        <label class="wide">在这条记录里的名称<input id="i-own-label" maxlength="80"></label>
        </div>`,
        '<button id="cancel" class="left">返回</button><button id="i-own-new">自定义属性</button><button id="i-own-use" class="primary" disabled>选用属性</button>');
      const select = $('#i-own-attribute');
      const label = $('#i-own-label');
      const update = () => {
        const a = db.attributes[select.value];
        label.placeholder = a?.name || '';
        $('#i-own-use').disabled = !a;
      };
      select.onchange = update;
      $('#i-own-use').onclick = () => {const a=db.attributes[select.value]; if(a) add(a,label.value.trim());};
      $('#i-own-new').onclick = () => editAttribute(null,{name:label.value.trim(),onBack:choose,onLocal:a => add(a,a.name)});
      onCancel = child.onBack;
      $('#cancel').onclick = onCancel;
    }
    choose();
  }
  function manageOwnField(entry) {
    if (!capture()) return;
    const child = childContext();
    const attribute = db.attributes[entry.attribute.id] || entry.attribute;
    dialog('设置本条属性', `<div class="body formgrid"><label class="wide">在这条记录里的名称<input id="i-own-name" value="${esc(entry.name)}" maxlength="80"></label>
        <small>${esc(attributeTypes[attribute.kind])}${attribute.unit ? ' · '+esc(attribute.unit) : ''}</small></div>`,
      '<button id="i-own-remove" class="left">从本条移除</button><button id="cancel">返回</button><button id="i-own-apply" class="primary">应用</button>');
    onCancel = child.onBack;
    $('#cancel').onclick = onCancel;
    $('#i-own-remove').onclick = () => {
      draft.own_fields.splice(draft.own_fields.indexOf(entry),1);
      fieldPage = Math.min(fieldPage,Math.max(0,Math.ceil(fields().length/valuePageSize)-1));
      child.onReturn();
    };
    $('#i-own-apply').onclick = () => {
      const name = $('#i-own-name').value.trim();
      if (!name) return msg('请填写本条属性名称。',$('#i-own-name'));
      entry.name = name;
      child.onReturn();
    };
  }
  function pickReferences() {
    if (!capture()) return;
    const child = childContext();
    const field = {name:'基础资料', kind:'reference', target:'*', multiple:true, onlyLists:true};
    const cells = draft.references.map(value => ({value,role:''}));
    openValuePicker(field,cells,{
      ownerId:id || null, onBack:child.onBack,
      onApply:chosen => {
        if (chosen.some(c => parents.some(p => p.key === c.value))) {
          child.onBack(); warn('所选资料会引用正在编辑的上级记录，请另选资料。'); return;
        }
        draft.references = chosen.map(c => c.value);
        child.onReturn();
      },
      onCreate:(name,resume) => editItem(null,{kind:'list',definitionId:'*',name,parents:chain,
        onSaved:resume,onBack:() => resume()})
    });
  }
  function addPlace(place) {
    if (!place || stock.some(r => r.place === place)) return;
    stock.push({place,n:0});
    stockPage = Math.floor((stock.length-1)/stockPageSize);
    editorDirty = true;
  }
  function editValues(f) {
    if (!capture()) return;
    const child = childContext();
    const apply = cells => {
      const returnsToParent = f.kind === 'reference' && cells.some(c => parents.some(p => p.key === c.value));
      if (returnsToParent) {
        child.onBack();
        warn('这个对象正在等待选用本次新建的资料。请另选目标，避免形成循环引用。');
        return;
      }
      const changed = JSON.stringify(definedCells(f)) !== JSON.stringify(cells);
      setCells(f,cells);
      if (changed) child.onReturn();
      else child.onBack();
    };
    if (!['option','reference','file'].includes(f.kind)) {
      editScalarValues(f,definedCells(f),apply,child.onBack,readCell);
      return;
    }
    if (!pickerStates.has(f.id)) pickerStates.set(f.id,{});
    openValuePicker(f,definedCells(f),{
      state:pickerStates.get(f.id), ownerId:id || null, onBack:child.onBack, onApply:apply,
      onCreate: f.kind === 'reference' ? (query,resume,recordKind) => {
        editItem(null,{definitionId:f.target, kind:recordKind, name:query, parents:chain,
          onSaved:itemId => resume(itemId), onBack:() => resume()});
      } : undefined
    });
  }
  function fillStockHandlers() {
    bindStockLocation(placeId => {
      if (!capture()) return false;
      addPlace(placeId);
      draw();
      return true;
    });
    $('#i-new-place').onclick = () => {
      if (!capture()) return;
      const child = childContext();
      editPlace(undefined,undefined,{onBack:child.onBack,onSaved:place => {addPlace(place);child.onReturn();focusAddedQuantity()}});
    };
    document.querySelectorAll('[data-q-remove]').forEach(b => b.onclick = () => {
      const index = Number(b.dataset.qRemove);
      if (!capture(index)) return;
      stock.splice(index,1);
      stockPage = Math.min(stockPage, Math.max(0, Math.ceil(stock.length/stockPageSize)-1));
      editorDirty = true; draw();
    });
    bindPages(delta => {stockPage += delta});
  }
  function go(next) {
    if (!capture()) return;
    const advance = steps().indexOf(next) > steps().indexOf(step);
    if (!id && advance) {
      if (!validateBasic()) return;
      if (steps().indexOf(next) > steps().indexOf('values') && !validateFields()) return;
      if (next === 'review' && !validateStock()) return;
    }
    changeStep(next);
  }
  async function save() {
    if (!capture() || !validateBasic() || !validateFields() || !validateStock()) return;
    const payload = buildPayload();
    const saved = await api('/api/items',id ? 'PUT' : 'POST',payload);
    if (context.onSaved) {
      // The write response is authoritative even if the next snapshot read fails.
      db.items[saved.id] = {...payload,...saved,quantity:stock.reduce((n,r) => n+Number(r.n),0),
        attachments:[],code:'P-'+saved.id.slice(0,8).toUpperCase()};
      returnToDraft(saved.id, context.onSaved);
      render();
      return;
    }
    await completeSave(() => {
      detail = saved.id;
      if (attachAfterSave) detailTab = 'files';
      else if (!id || !['values','stock','files'].includes(detailTab)) detailTab = 'overview';
      page = 0;
    });
  }
  function draw() {
    const route = steps();
    if (!route.includes(step)) step = 'basic';
    const index = route.indexOf(step);
    const label = !definition() && anyKind ? '记录' : kind === 'list' ? '基础资料' : '物料';
    const title = (id ? '编辑' : '新建') + (definition()?.name || label);
    const currentBody = {basic:basicBody,values:valueBody,stock:stockBody,review:reviewBody}[step]();
    const nav = route.map((s,i) => `<button data-step="${s}" ${!id && i>furthest ? 'disabled' : ''} class="${s===step?'active':''}" ${s===step?'aria-current="step"':''}>${id?'':(i+1)+' '}${labels[s]}</button>`).join('');
    const saveLabel = context.onSaved ? `保存${definition()?.name || label}并选用` : '保存'+(definition()?.name || label);
    const nextAction = {values:'填写属性值',stock:'登记位置和数量',review:'核对并保存'}[route[index + 1]];
    const next = !id && nextAction ? `<button id="i-next">${nextAction}</button>` : '';
    const primary = `${next}<button id="save" class="primary">${esc(saveLabel)}</button>`;
    const parent = parents.at(-1);
    dialog(title,`${parent ? `<small class="muted truncate">保存后返回 · ${esc(parent.draft.name || '正在填写的记录')}</small>` : ''}
      <div class="stepbar">${nav}</div><div class="body item-workflow">${currentBody}<small id="i-error" role="alert"></small></div>`,
      `<button id="cancel" class="left">取消</button>${!id && index>0?'<button id="i-prev">上一步</button>':''}${primary}`);
    onCancel = () => cancelGuard(context.onBack || hide);
    $('#cancel').onclick = onCancel;
    document.querySelectorAll('[data-step]').forEach(b => b.onclick = () => go(b.dataset.step));
    if ($('#i-next')) $('#i-next').onclick = () => go(route[index+1]);
    if ($('#i-prev')) $('#i-prev').onclick = () => go(route[index-1]);
    if ($('#save')) $('#save').onclick = () => act(save);
    if ($('#i-def')) $('#i-def').onchange = () => {basicCapture();draw();$('#i-def').focus()};
    if ($('#i-container')) $('#i-container').onchange = () => {basicCapture(); furthest=0;draw();$('#i-container').focus()};
    if ($('#i-new-kind')) $('#i-new-kind').onclick = newKind;
    if ($('#i-add-own')) $('#i-add-own').onclick = addOwnField;
    if ($('#i-references')) $('#i-references').onclick = pickReferences;
    if (step === 'stock') fillStockHandlers();
    if (step === 'values') {
      bindPages(delta => {fieldPage += delta});
      document.querySelectorAll('[data-pick-field]').forEach(b => b.onclick = () => editValues(fields().find(f => f.id===b.dataset.pickField)));
      document.querySelectorAll('[data-own-edit]').forEach(b => b.onclick = () => manageOwnField(draft.own_fields.find(f => f.id===b.dataset.ownEdit)));
    }
    if (step === 'review') {
      if ($('#i-attach-after')) $('#i-attach-after').onchange = () => {attachAfterSave = $('#i-attach-after').checked};
      bindPages(delta => {reviewPage += delta});
      const rows = reviewRows();
      document.querySelectorAll('[data-review-row]').forEach(b => b.onclick = () => {
        const r = rows[Number(b.dataset.reviewRow)];
        if (r.step === 'values') fieldPage = Math.floor(r.index/valuePageSize);
        if (r.step === 'stock' && r.index != null) stockPage = Math.floor(r.index/stockPageSize);
        go(r.step);
      });
    }
  }
  if (id) {
    const initial = context.step || ({values:'values',stock:'stock'}[detailTab]);
    if (steps().includes(initial)) step = initial;
    const fieldIndex = fields().findIndex(f => f.id === context.fieldId);
    if (fieldIndex >= 0) {step = 'values'; fieldPage = Math.floor(fieldIndex/valuePageSize)}
  }
  draw();
  if (context.fieldId && step === 'values') {
    const field = fields().find(f => f.id === context.fieldId);
    if (field && ['option','reference','file'].includes(field.kind)) editValues(field);
    else if (field) {
      const row=fields().indexOf(field)%valuePageSize;
      const input=$(`[data-pick-field="${field.id}"]`) || $(`[data-cell="${row}"]`);
      input?.focus();
    }
  }
}

function editScalarValues(field, current, onApply, onBack, readCell) {
  const cells = copy(current);
  const blank = () => ({value:null,role:''});
  if (!cells.length) cells.push(blank());
  let page = 0;
  const size = 4;
  function collect(omitIndex = -1) {
    try {
      for (const input of document.querySelectorAll('[data-cell]')) {
        const index = Number(input.dataset.cell);
        if (index === omitIndex) continue;
        cells[index] = readCell(field,input,index);
      }
      return true;
    } catch(error) {
      $('#i-error').textContent = error.message;
      return false;
    }
  }
  function draw() {
    const start = page*size;
    const rows = cells.slice(start,start+size).map((c,n) =>
      `<div class="item-field"><div>${cellEditor(field,c,start+n)}</div><button data-remove-cell="${start+n}">移除</button></div>`).join('');
    dialog(field.name,`<div class="body item-workflow"><div class="item-fields">${rows}</div>
      <div class="subpager"><button id="add-cell">添加值</button><small>${cells.length} 项</small><button id="cell-prev" ${!page?'disabled':''}>上一页</button><span>${page+1} / ${Math.max(1,Math.ceil(cells.length/size))}</span><button id="cell-next" ${start+size>=cells.length?'disabled':''}>下一页</button></div><small id="i-error" role="alert"></small></div>`,
      '<button id="cancel">取消</button><button id="apply-values" class="primary">填入此属性</button>');
    onCancel = onBack;
    $('#cancel').onclick = onBack;
    $('#add-cell').onclick = () => {if (collect()) {cells.push(blank());page=Math.floor((cells.length-1)/size);draw()}};
    $('#cell-prev').onclick = () => {if (collect()) {page--;draw()}};
    $('#cell-next').onclick = () => {if (collect()) {page++;draw()}};
    document.querySelectorAll('[data-remove-cell]').forEach(b => b.onclick = () => {
      const index = Number(b.dataset.removeCell);
      if (!collect(index)) return;
      cells.splice(index,1);
      page = Math.min(page,Math.max(0,Math.ceil(cells.length/size)-1));
      draw();
    });
    $('#apply-values').onclick = () => {if (collect()) onApply(cells.filter(c => c.value != null && c.value !== ''))};
  }
  draw();
}
