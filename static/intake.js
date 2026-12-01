'use strict';

const UNCLASSIFIED = '@uncategorized';
const intakeSelection = new Set();

function itemFieldEntries(snapshot, item) {
  const entries = (snapshot.definitions[item.definition_id]?.fields || []).map(field => ({
    scope:'category', field, cells:item.values[field.id] || []
  }));
  if (item.kind === 'material') {
    for (const id of Object.keys(snapshot.public_fields || {})) {
      const attribute = snapshot.attributes[id];
      if (attribute) entries.push({scope:'public', field:{...attribute,attribute_id:id,retired:attribute.status==='trashed'},
        cells:item.public_values?.[id] || []});
    }
  }
  for (const own of item.own_fields || []) {
    const attribute = snapshot.attributes[own.attribute.id] || own.attribute;
    entries.push({scope:'own',field:{...attribute,attribute_id:own.attribute.id,id:own.id,name:own.name},cells:own.values || []});
  }
  return entries;
}

function renderCatalogToolbar() {
  const material = view === 'items';
  const kind = material ? 'material' : 'list';
  const definition = db.definitions[selected];
  const actions = [btn(esc(catalogCreateLabel(kind)),'new-item','',true)];
  if (material) actions.push('<button id="common-settings">公共字段</button>');
  else actions.push('<button id="check-reference-cycles">检查循环引用</button>');
  if (definition) actions.push(btn('筛选 / 排序','filter-catalog'),btn('设置表格列','edit-columns',selected));
  title(material?'物料库':'基础资料',actions.join(''));
  $('#toolbar').innerHTML = `<input id="search" type="search" placeholder="搜索名称、编号或属性值" value="${esc(search)}">
    <select id="def-filter" aria-label="按种类浏览">${options([{id:UNCLASSIFIED,name:'未分类'},...defs()],selected,'全部种类')}</select>
    ${material?`<select id="qty-filter" aria-label="按库存筛选"><option value="">数量：全部</option>
      <option value="positive" ${quantityFilter==='positive'?'selected':''}>数量大于 0</option>
      <option value="zero" ${quantityFilter==='zero'?'selected':''}>数量等于 0</option></select>`:''}
    <button id="classify-selection" hidden>用所选记录建类</button>`;
  $('#search').oninput = e => {
    search=e.target.value;page=0;intakeSelection.clear();renderItemRows(kind);
  };
  $('#def-filter').onchange = e => {
    selected=e.target.value;page=0;intakeSelection.clear();
    catalogFilter={attribute:'',text:'',min:'',max:'',sort:'',direction:'asc'};render();
  };
  if(material) {
    $('#common-settings').onclick = editPublicFields;
    $('#qty-filter').onchange = e => {quantityFilter=e.target.value;page=0;intakeSelection.clear();renderItemRows(kind);};
  } else $('#check-reference-cycles').onclick = () => act(showReferenceCycles);
  $('#classify-selection').onclick = () => classifyAsNew([...intakeSelection].map(id=>db.items[id]));
  renderItemRows(kind);
}

function compareCatalogItems(a,b) {
  const field = catalogField(selected,catalogFilter.sort);
  if (field && !field.retired) {
    const av=comparable(field,a.values[field.id]?.[0]), bv=comparable(field,b.values[field.id]?.[0]);
    if (av===null && bv!==null) return 1;
    if (bv===null && av!==null) return -1;
    if (av!==bv) {
      const order=typeof av==='number'?av-bv:String(av??'').localeCompare(String(bv??''));
      return catalogFilter.direction==='desc'?-order:order;
    }
  }
  return a.name.localeCompare(b.name)||a.id.localeCompare(b.id);
}

function renderItemRows(kind) {
  const definition = db.definitions[selected];
  const quantity = kind==='material';
  const columns = [];
  if (quantity) {
    for (const [id,visible] of Object.entries(db.public_fields || {})) {
      if (visible && db.attributes[id]) columns.push({scope:'public',field:db.attributes[id]});
    }
  }
  for (const field of definition?.fields || []) {
    if (field.visible && !field.retired) columns.push({scope:'category',field});
  }
  const term=search.trim().toLocaleLowerCase();
  const rows=all(db.items).filter(item=>{
    if (item.kind!==kind || (selected===UNCLASSIFIED && item.definition_id) || (definition && item.definition_id!==selected)) return false;
    if (quantity && quantityFilter && (quantityFilter==='zero'?item.quantity!==0:item.quantity===0)) return false;
    if (term) {
      const searchValues = [item.name,item.id,item.code,item.model];
      for(const {field,cells} of itemFieldEntries(db,item)) {
        if(!field.retired) searchValues.push(...cells.map(cell=>cellDisplay(field,cell)));
      }
      if (!searchValues.some(v=>String(v??'').toLocaleLowerCase().includes(term))) return false;
    }
    return matchesCatalog(item);
  }).sort(compareCatalogItems);
  const visible = pageData(rows);
  const choose = !definition && rows.some(item=>!item.definition_id);
  const nameHeading = (choose?'<input id="pick-page" aria-label="选择本页未分类记录" type="checkbox"> ':'') + '名称 / 型号';
  const showReferences = quantity && rows.some(item=>item.references?.length);
  const headings=[nameHeading,...(!definition?['种类']:[]),...(quantity?['数量','存放']:[]),...(showReferences?['资料引用']:[]),
    ...columns.map(({field})=>esc(field.name)+(field.unit?' / '+esc(field.unit):''))];
  const widths=[220,...(!definition?[140]:[]),...(quantity?[100,120]:[]),...(showReferences?[90]:[]),...columns.map(()=>170)];
  const trs=visible.map(item=>{
    const pick=choose&&!item.definition_id?`<input data-pick="${esc(item.id)}" type="checkbox" aria-label="选择${esc(item.name)}" ${intakeSelection.has(item.id)?'checked':''}> `:'';
    const cells=columns.map(({scope,field})=>{
      const values=(scope==='public'?item.public_values:item.values)?.[field.id] || [];
      const value=values.map(c=>cellDisplay(field,c)).join('；');
      return `<td title="${esc(value)}">${values.length?`<button class="link" data-cell-view="${esc(item.id)}" data-attr="${esc(field.id)}" data-scope="${scope}">${esc(value)}</button>`:'—'}</td>`;
    }).join('');
    return `<tr><td>${pick}${link(item.name,'item',item.id)}<small>${esc(item.model||item.code)}</small></td>
      ${definition?'':'<td>'+esc(db.definitions[item.definition_id]?.name || '未分类')+'</td>'}
      ${quantity?`<td>${esc(item.quantity)} ${esc(item.unit)}</td><td>${link(item.container?'实例':Object.keys(item.quantities).length+' 处','stock',item.id)}</td>`:''}
      ${showReferences?'<td>'+(item.references?.length?link(item.references.length+' 项','view-references',item.id):'—')+'</td>':''}
      ${cells}</tr>`;
  });
  $('#content').innerHTML=rows.length?`<div class="table-scroll"><table class="catalog-table" style="min-width:${widths.reduce((a,b)=>a+b,0)}px">
    <colgroup>${widths.map(w=>'<col style="width:'+w+'px">').join('')}</colgroup><thead><tr>${headings.map(h=>'<th>'+h+'</th>').join('')}</tr></thead>
    <tbody>${trs.join('')}</tbody></table></div>`:catalogEmptyState(kind);
  const picks=[...document.querySelectorAll('[data-pick]')], allPick=$('#pick-page');
  for (const id of intakeSelection) if (!db.items[id] || db.items[id].definition_id) intakeSelection.delete(id);
  function syncPicks() {
    const button=$('#classify-selection');
    button.hidden=!intakeSelection.size;
    button.textContent='用所选'+(quantity?'物料':'资料')+'建类（'+intakeSelection.size+'）';
    if (!allPick) return;
    const count=picks.filter(p=>p.checked).length;
    allPick.checked=!!count&&count===picks.length;allPick.indeterminate=count>0&&count<picks.length;
    allPick.disabled=!picks.length;
  }
  function pick(box) { if(box.checked) intakeSelection.add(box.dataset.pick);else intakeSelection.delete(box.dataset.pick); }
  for (const box of picks) box.onchange=()=>{pick(box);syncPicks();};
  if(allPick) allPick.onchange=()=>{for(const box of picks){box.checked=allPick.checked;pick(box);}syncPicks();};
  syncPicks();
  document.querySelectorAll('[data-cell-view]').forEach(b=>b.onclick=()=>viewCells(b.dataset.cellView,b.dataset.attr,b.dataset.scope));
}

function intakeOverview(item,kindName) {
  const summary = (name,value) => '<div><small>'+esc(name)+'</small>'+value+'</div>';
  const references=item.references || [];
  return '<div class="details">'+[
    summary('所属种类',esc(kindName)),
    summary('数量',item.kind==='material'?esc(item.quantity)+' '+esc(item.unit):'不记录库存'),
    summary('型号',esc(item.model||'—')),
    summary('资料引用',references.length?btn(esc((db.items[references[0]]?.name||'资料')+(references.length>1?' 等 '+references.length+' 条':'')),'view-references',item.id):'—'),
    summary('属性字段',itemFieldEntries(db,item).length+' 项'),
    summary('备注',item.notes?'<div class="truncate">'+esc(item.notes)+'</div>'+link('查看完整备注','notes',item.id):'—')
  ].join('')+'</div>';
}

function viewGeneralReferences(item) {
  const state={page:0};
  function draw() {
    const {visible,pager}=catalogPage(item.references || [],state);
    dialog('资料引用 · '+item.name,'<section class="body catalog-sheet"><div class="cat-rows">'+visible.map(id=>
      '<div class="cat-choice-row">'+link(db.items[id]?.name||id,'open-intake-reference',id)+'</div>').join('')+'</div>'+pager+'</section>',
      '<button id="close">关闭</button>');
    bindCatalogPage(state,draw);onCancel=hide;$('#close').onclick=hide;
    $('#editor').querySelectorAll('[data-do="open-intake-reference"]').forEach(b=>b.onclick=()=>{
      hide();detail=b.dataset.id;detailTab='overview';page=0;render();
    });
  }
  draw();
}

function intakeFieldTable(item) {
  const labels={category:'种类',public:'公共',own:'本条'};
  const entries=itemFieldEntries(db,item).filter(e=>!e.field.retired || e.cells.length);
  if (!entries.length) return empty('尚未填写属性',btn('编辑记录','edit-item',item.id));
  return table(['属性','来源','值','操作'],pageData(entries).map(({field,scope,cells})=>{
    const text=cells.map(cell=>cellDisplay(field,cell)).join('；');
    return `<tr><td>${esc(field.name)}${field.retired?'（已停用）':''}</td><td>${labels[scope]}</td>
      <td title="${esc(text)}">${esc(text||'—')}</td><td>
      <button class="link" data-do="view-field" data-id="${esc(field.id)}" data-scope="${scope}">查看</button>
      ${scope==='category'&&!field.retired&&!field.required&&cells.length?link('清空','clear-field',field.id):''}</td></tr>`;
  }),['28%','12%','42%','18%']);
}

function editPublicFields() {
  const expected=copy(db.public_fields || {}), draft={...expected};
  const state={page:0,query:''};
  function draw() {
    const term=state.query.trim().toLocaleLowerCase();
    const attrs=all(db.attributes).filter(a=>Object.hasOwn(expected,a.id) || !a.status || a.status==='active')
      .filter(a=>attributeCaption(a).toLocaleLowerCase().includes(term)).sort((a,b)=>a.name.localeCompare(b.name));
    const {visible,pager}=catalogPage(attrs,state);
    const body=`<div class="cat-tools">${catalogSearch(state,'查找属性库中的字段')}</div><div class="cat-rows">
      ${visible.map(a=>`<div class="intake-setting-row"><span class="cat-truncate" title="${esc(attributeCaption(a))}">${esc(a.name)}<small> · ${esc(attributeTypes[a.kind])}</small></span>
        <label class="inline"><input data-common="${esc(a.id)}" type="checkbox" ${Object.hasOwn(draft,a.id)?'checked':''}>所有物料可用</label>
        <label class="inline"><input data-show-common="${esc(a.id)}" type="checkbox" ${draft[a.id]?'checked':''} ${!Object.hasOwn(draft,a.id)?'disabled':''}>显示为列</label></div>`).join('') ||
      '<p class="muted">'+(term?'没有匹配的属性。':'属性库暂无可用字段。')+'</p>'}</div>${pager}`;
    catalogForm('物料公共字段','可用范围包括未分类物料',body,'<button id="cancel">取消</button><button id="save-common" class="primary">保存设置</button>');
    bindCatalogCancel();bindCatalogPage(state,draw);
    $('#editor').querySelectorAll('[data-common]').forEach(box=>box.onchange=()=>{
      const id=box.dataset.common;
      if(box.checked)draft[id]=false;else delete draft[id];
      const col=box.closest('.intake-setting-row').querySelector('[data-show-common]');
      col.checked=!!draft[id];col.disabled=!box.checked;
    });
    $('#editor').querySelectorAll('[data-show-common]').forEach(box=>box.onchange=()=>{draft[box.dataset.showCommon]=box.checked;});
    $('#save-common').onclick=()=>act(async()=>{
      await api('/api/public-fields','PUT',{fields:draft,expected});await completeSave();
    });
  }
  draw();
}

// A retry of the same confirmed changes carries the original request ID.
function classificationSubmitter(requestId) {
  let previous;
  return request => {
    const fingerprint = JSON.stringify(request);
    if (previous !== undefined && fingerprint !== previous) requestId = makeId();
    previous = fingerprint;
    return api('/api/classify','POST',{...request,request_id:requestId});
  };
}

function classifyAsNew(items) {
  if (!items.length) return;
  const request = {items:items.map(({id,revision})=>({id,revision})),name:'',request_id:makeId()};
  const submit=classificationSubmitter(request.request_id);
  act(async()=>{
    const preview = await api('/api/classify/preview','POST',request);
    const choices = new Set(preview.fields.filter(f=>f.default&&!f.conflict).map(f=>f.key));
    const state = {page:0,reserveRows:1};
    function draw() {
      const {visible,pager}=catalogPage(preview.fields,state);
      const fieldRows=visible.map(f=>`<label class="intake-promotion">
        <input data-promotion="${esc(f.key)}" type="checkbox" ${choices.has(f.key)?'checked':''} ${f.conflict?'disabled':''}>
        <span class="cat-truncate">${esc(f.name)}<small> · ${esc(attributeTypes[f.kind]||f.kind)}${f.unit?' / '+esc(f.unit):''}</small></span>
        <span class="cat-truncate" title="${esc(f.conflict||f.warning)}">${esc(f.conflict||f.warning||(f.count+'/'+items.length+' 条已登记'))}</span></label>`).join('');
      const content = `<label>种类名称<input id="intake-kind-name" value="${esc(request.name)}" placeholder="输入新种类名称"></label>
        <div class="cat-rows">${fieldRows||'<p class="muted">所选记录没有本条属性，仍可建类。</p>'}</div>${pager}`;
      catalogForm('用所选记录建类',items.length+' 条记录 · 选择要加入种类的字段',content,
        '<button id="cancel">取消</button><button id="create-kind-items" class="primary">建立种类并归类</button>');
      bindCatalogCancel();bindCatalogPage(state,draw);
      $('#intake-kind-name').oninput=e=>{request.name=e.target.value;};
      $('#editor').querySelectorAll('[data-promotion]').forEach(b=>b.onchange=()=>{
        if(b.checked)choices.add(b.dataset.promotion);else choices.delete(b.dataset.promotion);
      });
      $('#create-kind-items').onclick=()=>act(async()=>{
        request.name=$('#intake-kind-name').value.trim();
        if(!request.name)return catalogIssue('请填写种类名称。','#intake-kind-name');
        const outcome=await submit({...request,selected:[...choices].sort()});
        await finishClassify(outcome.definition_id);
      });
    }
    draw();
  });
}

async function finishClassify(definitionId) {
  await completeSave(()=>{
    intakeSelection.clear();detail=null;selected=definitionId;page=0;search='';quantityFilter='';
    catalogFilter={attribute:'',text:'',min:'',max:'',sort:'',direction:'asc'};
  });
}

function classifyIntoExisting(item) {
  let chosen = '';
  const request = {items:[{id:item.id,revision:item.revision,values:{}}],request_id:makeId()};
  const submit=classificationSubmitter(request.request_id);
  const extraValues=request.items[0].values;
  function choose() {
    dialog('加入已有种类','<section class="body catalog-sheet"><label>选择种类<select id="assign-target" data-searchable>'+
      options(defs(),chosen)+'</select></label></section>',
      '<button id="cancel">取消</button><button id="assign-preview" class="primary">下一步</button>');
    bindCatalogCancel();
    $('#assign-preview').onclick=()=>act(async()=>{
      const id=$('#assign-target').value;
      if(!id)return msg('请选择种类。',$('#assign-target'));
      if(chosen!==id) for(const field in extraValues) delete extraValues[field];
      chosen=id;
      request.definition_id=id;request.definition_revision=db.definitions[id].revision;
      const preview=await api('/api/classify/preview','POST',request);
      review(preview);
    });
  }
  function editMissing(field,back) {
    const cells=extraValues[field.id] || [];
    const apply=values=>{if(values.length)extraValues[field.id]=values;else delete extraValues[field.id];editorDirty=true;back();};
    if (['reference','option','file'].includes(field.kind)) {
      return openValuePicker(field,cells,{ownerId:item.id,onBack:back,onApply:apply});
    }
    if(field.multiple)return editScalarValues(field,cells,apply,back,collectCell);
    dialog(field.name,'<section class="body catalog-sheet"><label>'+esc(field.name)+cellEditor(field,cells[0]||{value:null},0)+'</label></section>',
      '<button id="cancel">返回</button><button id="required-apply" class="primary">填入此字段</button>');
    onCancel=back;$('#cancel').onclick=back;
    $('#required-apply').onclick=()=>act(()=>{
      const input=$('[data-cell]');
      if(!input.checkValidity())throw Error('请填写有效的'+field.name+'。');
      const cell=collectCell(field,input,0);
      apply(cell.value==null||cell.value===''?[]:[cell]);
    });
  }
  function review(preview) {
    const fields=preview.fields||[];
    const definition=db.definitions[chosen];
    const required=(preview.missing_required||[]).filter(r=>r.item_id===item.id)
      .map(r=>definition.fields.find(f=>f.id===r.binding_id)).filter(Boolean);
    const rows=[...required.map(field=>({field})),...fields.map(match=>({match}))];
    const state={page:0};
    function draw() {
      const {visible,pager}=catalogPage(rows,state);
      const content='<div class="cat-rows">'+ (visible.map(({field,match})=>{
        if (field) {
          const cells=extraValues[field.id]||[];
          return `<div class="cat-choice-row"><span>${esc(field.name)} · 必填</span><small class="cat-truncate">${esc(cells.map(c=>cellDisplay(field,c)).join('；')||'待填写')}</small><button data-required-field="${esc(field.id)}">填写</button></div>`;
        }
        return `<div class="cat-choice-row"><span>${esc(match.name)}</span><small title="${esc(match.conflict||match.warning)}">${esc(match.conflict||match.warning||(match.default?'带入种类':'保留在本条'))}</small></div>`;
      }).join('') || '<p class="muted">可直接归入此种类。</p>')+'</div>'+pager;
      catalogForm('确认归类',item.name+' → '+definition.name,content,
        '<button id="cancel">取消</button><button id="assign-back">上一步</button><button id="assign-apply" class="primary">确认归类</button>');
      bindCatalogCancel();bindCatalogPage(state,draw);
      $('#assign-back').onclick=choose;
      $('#editor').querySelectorAll('[data-required-field]').forEach(b=>b.onclick=()=>editMissing(
        required.find(f=>f.id===b.dataset.requiredField),draw));
      $('#assign-apply').onclick=()=>act(async()=>{
        const missing=required.find(f=>!extraValues[f.id]?.length);
        if(missing)return editMissing(missing,draw);
        const outcome=await submit(request);
        await finishClassify(outcome.definition_id);
      });
    }
    draw();
  }
  choose();
}
