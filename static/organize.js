'use strict';

let attributeScope = 'catalog';
let expandedAttribute = '', blockedAttribute = '', usagePage = 0;
let lastRemoval = null;

// Index each binding once. Several roles on one record still count as one record.
function attributeUsageIndex() {
  const index = new Map();
  function usageOf(attributeId) {
    if (!index.has(attributeId)) index.set(attributeId,{kinds:new Set(),records:new Set(),entries:[]});
    return index.get(attributeId);
  }
  for (const d of all(db.definitions)) {
    for (const field of d.fields) {
      const usage = usageOf(field.attribute_id);
      usage.kinds.add(d.id);
      usage.entries.push({owner:d,field,kind:true});
    }
  }
  for (const id of Object.keys(db.public_fields || {})) {
    usageOf(id).entries.push({global:true});
  }
  for (const item of all(db.items)) {
    for (const {field,cells,scope} of itemFieldEntries(db,item)) {
      if (!field.attribute_id || (!cells.length && scope !== 'own')) continue;
      const usage = usageOf(field.attribute_id);
      if (cells.length) usage.records.add(item.id);
      usage.entries.push({owner:item,field,scope});
    }
  }
  return index;
}

function usageRows(a, usage) {
  const size = 4;
  const pages = Math.ceil(usage.entries.length / size);
  usagePage = Math.min(usagePage,pages-1);
  const rows = usage.entries.slice(usagePage*size,(usagePage+1)*size).map(({owner,field,kind,global,scope}) => {
    if (global) return '<div class="usage-entry"><small>公共属性</small><span>所有物料</span></div>';
    const action = kind ? '种类字段' : field.retired ? '查看旧值' : '编辑参数';
    const library = kind ? '种类' : owner.kind==='material' ? '物料' : '基础资料';
    return `<div class="usage-entry"><small>${library}</small><span title="${esc(owner.name)}">${esc(owner.name)}</span>
      <span title="${esc(field.name)}">${esc(field.name)}${field.retired?'（已停用）':''}</span>
      <button class="link" data-usage-owner="${esc(owner.id)}" data-binding="${esc(field.id)}" data-scope="${esc(scope || 'category')}" data-owner-kind="${kind?'definition':'record'}">${action}</button></div>`;
  }).join('');
  const pager = pages>1 ? `<div class="usage-pager"><button id="usage-prev" ${usagePage===0?'disabled':''}>上一页</button>
    <small>${usagePage+1} / ${pages}</small><button id="usage-next" ${usagePage+1===pages?'disabled':''}>下一页</button></div>` : '';
  return `<tr><td colspan="5" class="usage-details" id="attribute-dependencies">
    ${blockedAttribute===a.id?'<p role="status">这个属性仍有引用。已填值可先用「字段整理」迁移，再移除种类中的字段。</p>':''}
    ${rows}${pager}</td></tr>`;
}

function renderAttributes() {
  title('属性库', btn('字段整理','organize') + btn('新建属性','new-attribute','',true));
  if (lastRemoval && (db.attributes[lastRemoval.id]?.revision!==lastRemoval.revision || db.attributes[lastRemoval.id]?.status!=='trashed')) lastRemoval=null;
  $('#toolbar').innerHTML = '<label class="inline">范围 <select id="attribute-scope"><option value="catalog">全部在库属性</option><option value="retired">已停用</option><option value="trashed">回收站</option></select></label>'+
    (lastRemoval?'<span role="status" class="truncate">已删除「'+esc(db.attributes[lastRemoval.id].name)+'」</span>'+link('撤销','undo-attribute',lastRemoval.id):'');
  $('#attribute-scope').value = attributeScope;
  $('#attribute-scope').onchange = e => {attributeScope=e.target.value;expandedAttribute=blockedAttribute='';page=0;render();};
  const index=attributeUsageIndex();
  const rows=all(db.attributes).filter(a=>attributeScope==='catalog'?a.status!=='trashed':a.status===attributeScope)
    .sort((a,b)=>a.name.localeCompare(b.name));
  const visible=pageData(rows);
  if (!visible.some(a=>a.id===expandedAttribute)) expandedAttribute=blockedAttribute='';
  const html=visible.map(a=>{
    const usage=index.get(a.id), open=!!usage && expandedAttribute===a.id;
    const usageLabel=usage ? (Object.hasOwn(db.public_fields || {},a.id)?'公共 · ':'')+usage.kinds.size+' 个种类 · '+usage.records.size+' 条记录' : '未使用';
    const uses=usage ? `<button class="link" data-do="usage" data-id="${esc(a.id)}" aria-expanded="${open}" ${open?'aria-controls="attribute-dependencies"':''}>${usageLabel} ${open?'▴':'▾'}</button>` : usageLabel;
    const actions=a.status==='trashed' ? link('恢复','restore-attribute',a.id) :
      link('编辑','edit-attribute',a.id)+' '+(a.status==='retired'?link('恢复','restore-attribute',a.id):link('停用','retire-attribute',a.id))+' '+link('删除','delete-attribute',a.id);
    return `<tr><td>${esc(a.name)}${a.status==='retired'?'<small>已停用</small>':''}</td>
      <td>${esc(attributeTypes[a.kind])} ${esc(a.unit)}</td><td>${a.multiple?'多项':'单项'}</td><td>${uses}</td><td>${actions}</td></tr>`+
      (open?usageRows(a,usage):'');
  });
  $('#content').innerHTML=rows.length?'<div class="attribute-table">'+table(['属性','类型 / 单位','取值','用在哪里','操作'],html,['22%','20%','8%','26%','24%'])+'</div>':empty('此范围内没有属性');
  for (const dir of ['prev','next']) {
    const b=$('#usage-'+dir);
    if(b)b.onclick=()=>{usagePage+=dir==='next'?1:-1;renderAttributes();};
  }
  $('#content').querySelectorAll('[data-usage-owner]').forEach(b=>b.onclick=()=>{
    const {usageOwner:id,binding:fieldId,ownerKind}=b.dataset;
    if(ownerKind==='definition') return editDefinition(id,{fieldId});
    const f=catalogField(db.items[id].definition_id,fieldId);
    if(f?.retired && b.dataset.scope === 'category') viewCells(id,fieldId);
    else editItem(id,{step:'values',fieldId: ['public','own'].includes(b.dataset.scope) ? b.dataset.scope+':'+fieldId : fieldId});
  });
}

function showUsage(id,blocked=false) {
  expandedAttribute=blocked || expandedAttribute!==id ? id : '';
  blockedAttribute=blocked ? id : '';
  usagePage=0;
  renderAttributes();
  $('#content').querySelector('[data-do="usage"][data-id="'+id+'"]')?.focus();
}

async function setAttributeStatus(a,status) {
  const result=await api('/api/attributes','PUT',{...a,status});
  if(status==='trashed')lastRemoval={id:a.id,revision:result.revision,previous:a.status||'active'};
  else if(lastRemoval?.id===a.id)lastRemoval=null;
  db.attributes[a.id]=result;
  if(status==='retired')hide();
  render();
  try { await refresh(); }
  catch(error){msg('属性状态已保存，请点击“刷新数据”更新列表。\n'+error.message,null,'已保存，列表未更新');}
}

async function deleteAttribute(id) {
  if(saving)return;
  if(attributeUsageIndex().has(id))return showUsage(id,true);
  try { await setAttributeStatus(db.attributes[id],'trashed'); }
  catch(error) {
    // Another window can add a binding without changing the attribute revision.
    if(error.status===400){
      await refresh();
      if(view==='attributes' && attributeUsageIndex().has(id))return showUsage(id,true);
    }
    throw error;
  }
}

function retireAttribute(id) {
  const a=db.attributes[id];
  catalogForm('停用属性 · '+a.name,'','<p>已有字段可以继续填写。新字段将无法选用这个属性。</p>',
    '<button id="cancel">取消</button><button id="retire-confirm" class="primary">停用属性</button>');
  $('#cancel').onclick=onCancel=hide;
  $('#retire-confirm').onclick=()=>act(()=>setAttributeStatus(a,'retired'));
}

function clearField(itemId,fieldId) {
  const item = db.items[itemId], field = catalogField(item.definition_id,fieldId);
  catalogForm('清空'+field.name,item.name,'<p>将清空这条记录中该字段的 '+item.values[fieldId].length+' 项值。</p>',
    '<button id="cancel">取消</button><button class="primary" id="clear-value">清空本字段</button>');
  $('#cancel').onclick = onCancel = hide;
  $('#clear-value').onclick = () => act(async()=>{
    const payload=itemPayload(item);
    delete payload.values[fieldId];
    await api('/api/items','PUT',payload);
    await completeSave();
  });
}

function organizeList() {
  editorDirty = false;
  const state = {page:0};
  function draw() {
    const list = catalogPage(all(db.drafts||{}),state);
    catalogForm('字段整理','整理草稿',
      `<div class="cat-rows">${list.visible.map(d=>`<div class="cat-choice-row"><span>${esc(db.definitions[d.definition_id].name)} / ${esc(catalogField(d.definition_id,d.source)?.name || '已移除字段')}</span>
      <small>待整理 ${Object.keys(d.rows).length} 条</small><button data-resume="${esc(d.id)}">继续整理</button></div>`).join('') || '<p>还没有整理草稿。</p>'}</div>${list.pager}`,
      '<button id="cancel">关闭</button><button id="org-new" class="primary">新建整理</button>');
    $('#cancel').onclick = onCancel = hide;
    bindCatalogPage(state,draw);
    $('#org-new').onclick = newOrganization;
    $('#editor').querySelectorAll('[data-resume]').forEach(b=>b.onclick=()=>editOrganization(copy(db.drafts[b.dataset.resume])));
  }
  draw();
}

function newOrganization() {
  catalogForm('新建字段整理','选择要迁移原值的字段',
    `<label>种类<select id="org-kind" data-searchable>${options(defs(),'')}</select></label>
     <label>来源字段<select id="org-source"></select></label>`,
    '<button id="cancel">返回</button><button id="org-start" class="primary">逐条核对</button>');
  $('#cancel').onclick = onCancel = organizeList;
  function sources() {
    const d = db.definitions[$('#org-kind').value];
    const items = all(db.items).filter(i=>i.definition_id===d?.id);
    const fields = (d?.fields||[]).filter(f=>items.some(i=>i.values[f.id]?.length));
    $('#org-source').innerHTML = options(fields,'',fields.length?'选择已有值的字段':'没有已填字段');
    $('#org-start').disabled = !$('#org-source').value;
  }
  $('#org-kind').onchange = sources;
  $('#org-source').onchange = () => {$('#org-start').disabled=!$('#org-source').value;};
  $('#org-start').onclick = () => {
    const definition = db.definitions[$('#org-kind').value], source = $('#org-source').value;
    const rows = {};
    for (const item of all(db.items)) {
      if(item.definition_id===definition.id && item.values[source]?.length) rows[item.id]=freshRow(item,source);
    }
    editorDirty = true;
    editOrganization({id:'',revision:0,definition_id:definition.id,definition_revision:definition.revision,source,rows});
  };
  sources();
}

function freshRow(item,source) {
  return {revision:item.revision,targets:(item.values[source]||[]).map(()=>[])};
}

function migrationIssue(draft,item) {
  const d=db.definitions[draft.definition_id], source=catalogField(d.id,draft.source), row=draft.rows[item.id];
  if (!source || d.revision!==draft.definition_revision || item.revision!==row.revision) return '需要重新核对';
  if (source.required && !source.retired) return '来源仍为必填';
  const cells=item.values[source.id]||[];
  if (!cells.length || cells.length!==row.targets.length) return '来源值已变动';
  const additions=new Map();
  for (const [index,targets] of row.targets.entries()) {
    if (!targets.length) return '待选去向';
    for (const id of targets) {
      const f=catalogField(d.id,id), cell=cells[index];
      if (!f || f.retired || f.kind!==source.kind || f.unit!==source.unit) return '去向已变动';
      if (f.kind==='option' && !f.options.includes(cell.value)) return '枚举项不匹配';
      if (f.kind==='reference' && f.target!=='*' && db.items[cell.value]?.definition_id!==f.target) return '引用范围不符';
      if (!additions.has(id)) additions.set(id,[]);
      additions.get(id).push(cell);
    }
  }
  for (const [id,values] of additions) {
    const existing=item.values[id]||[];
    const target=catalogField(d.id,id);
    if (target.multiple && target.kind!=='option' && existing.length+values.length>100) return '目标值数量超限';
    if (!target.multiple && (values.length>1 || (existing.length && !sameCell(existing[0],values[0])))) return '目标单值冲突';
  }
  return '';
}

function sameCell(a,b) {
  if ((a.role||'')!==(b.role||'')) return false;
  if (typeof a.value==='object' && a.value!==null) return a.value.min===b.value?.min && a.value.max===b.value?.max;
  return a.value===b.value;
}

function editOrganization(draft) {
  const paging={page:0}, selected=new Set();
  const definition=()=>db.definitions[draft.definition_id];
  const source=()=>catalogField(draft.definition_id,draft.source);
  const name=()=>definition().name+' / '+(source()?.name||'已移除字段');
  async function persist() {
    const saved=await api('/api/organize/save','POST',draft);
    Object.assign(draft,saved);
    (db.drafts ||= {})[draft.id]=copy(saved);
    editorDirty=false;
  }
  function draw() {
    const list=catalogPage(Object.keys(draft.rows),paging);
    const changed=definition().revision!==draft.definition_revision;
    for (const id of selected) if (migrationIssue(draft,db.items[id])) selected.delete(id);
    const rows=list.visible.map(id=>{
      const item=db.items[id], issue=migrationIssue(draft,item);
      if(issue) selected.delete(id);
      return `<div class="cat-choice-row"><label class="inline cat-truncate"><input type="checkbox" data-batch="${esc(id)}" ${selected.has(id)?'checked':''} ${issue?'disabled':''}>${esc(item.name)}</label>
        <small>${issue||'可提交'}</small><button data-match="${esc(id)}">逐项对照</button></div>`;
    }).join('');
    catalogForm('字段整理', name()+' · 剩余 '+Object.keys(draft.rows).length+' 条',
      `${changed?'<button id="org-review">按当前种类重新核对全部映射</button>':''}<div class="cat-rows">${rows}</div>${list.pager}`,
      '<button id="cancel">返回</button>'+(draft.id?'<button id="org-discard">丢弃草稿</button>':'')+
      '<button id="org-save">保存进度并退出</button><button id="org-apply" class="primary">提交已选记录</button>');
    bindCatalogPage(paging,draw);
    bindCatalogCancel(organizeList);
    function selection() {
      $('#org-apply').textContent='提交已选 '+selected.size+' 条';
      $('#org-apply').disabled=!selected.size || changed;
    }
    selection();
    $('#editor').querySelectorAll('[data-batch]').forEach(b=>b.onchange=()=>{if(b.checked)selected.add(b.dataset.batch);else selected.delete(b.dataset.batch);selection();});
    $('#editor').querySelectorAll('[data-match]').forEach(b=>b.onclick=()=>compare(b.dataset.match));
    if($('#org-review')) $('#org-review').onclick=()=>{
      if(!source()) return catalogIssue('来源字段已移除，请丢弃草稿并重新选择来源。');
      const remaining=Object.keys(draft.rows).filter(id=>db.items[id].values[draft.source]?.length);
      if (!remaining.length) return catalogIssue('所有记录的来源字段均已清空，可以丢弃此草稿。');
      draft.rows=Object.fromEntries(remaining.map(id=>[id,freshRow(db.items[id],draft.source)]));
      draft.definition_revision=definition().revision;selected.clear();editorDirty=true;draw();
    };
    $('#org-save').onclick=()=>act(async()=>{await persist();organizeList();});
    if($('#org-discard')) $('#org-discard').onclick=()=>{
      catalogForm('丢弃整理草稿',name(),'<p>清除剩余记录的整理进度。已经提交的记录保留现有值。</p>',
        '<button id="cancel">返回</button><button id="org-confirm">丢弃草稿</button>');
      $('#cancel').onclick=onCancel=draw;
      $('#org-confirm').onclick=()=>act(async()=>{await api('/api/organize/discard','POST',{id:draft.id,revision:draft.revision});delete db.drafts[draft.id];organizeList();});
    };
    $('#org-apply').onclick=()=>act(async()=>{
      await persist();
      try {
        await api('/api/organize/apply','POST',{id:draft.id,revision:draft.revision,items:[...selected]});
      } catch(error) {
        await refresh();draw();throw error;
      }
      await completeSave();
      if(!$('#error').open) organizeList();
    });
  }
  function compare(id,index=0) {
    const item=db.items[id], row=draft.rows[id], cells=item.values[draft.source]||[], field=source();
    if(definition().revision!==draft.definition_revision) return catalogIssue('请先按当前种类重新核对全部映射。');
    if(row.revision!==item.revision || !cells.length) {
      catalogForm('重新核对',item.name,'<p>记录已经修改。重新读取会清除本条原先选择的去向。</p>',
        `<button id="cancel">返回</button><button id="org-reload">${cells.length?'按当前记录核对':'从待整理清单移除'}</button>`);
      $('#cancel').onclick=onCancel=draw;
      $('#org-reload').onclick=()=>{selected.delete(id);editorDirty=true;
        if(cells.length){draft.rows[id]=freshRow(item,draft.source);compare(id);}
        else if (Object.keys(draft.rows).length>1) {delete draft.rows[id];draw();}
        else {draw();catalogIssue('这条记录已清空，也是草稿的最后一条。可以丢弃此草稿。');}
      };return;
    }
    const cell=cells[index], targets=row.targets[index], targetsState={page:0,reserveRows:2};
    const compatible=definition().fields.filter(f=>f.id!==field.id && !f.retired && f.kind===field.kind && f.unit===field.unit);
    function display() {
      const list=catalogPage(compatible,targetsState);
      const rows=list.visible.map(f=>{
        const current=item.values[f.id]||[], picked=targets.includes(f.id);
        const first=current.length?cellDisplay(f,current[0]):'空';
        const conflict=picked && !f.multiple && (current.length && !sameCell(current[0],cell) || row.targets.filter(ids=>ids.includes(f.id)).length>1);
        const output=conflict ? '单值冲突' : picked ? (f.multiple && current.length ? first+' … + ' : '')+cellDisplay(field,cell) : first;
        return `<div class="org-target"><label class="cat-truncate"><input type="checkbox" data-target="${esc(f.id)}" ${picked?'checked':''}> ${esc(f.name)}</label>
          <span title="${esc(first)}">${esc(first)}${current.length>1?' 等 '+current.length+' 项':''}</span><span title="${esc(output)}">${esc(output)}</span><button data-inspect="${esc(f.id)}">明细</button></div>`;
      }).join('');
      catalogForm(item.name+' · 逐项对照',field.name+' · 原值 '+(index+1)+' / '+cells.length,
        `<div class="cat-summary cat-truncate" title="${esc(cellDisplay(field,cell))}">${esc(cellDisplay(field,cell))}</div>
        <div class="org-target"><b>目标字段</b><b>现有值</b><b>本项写入后</b></div><div class="cat-rows">${rows||'暂无类型、单位相同的目标字段。'}</div>${list.pager}`,
        '<button id="org-done">返回记录列表</button><button id="org-add-field">添加目标字段</button><button id="org-prev">上一个原值</button><button id="org-next">下一个原值</button>');
      bindCatalogPage(targetsState,display);
      $('#editor').querySelectorAll('[data-inspect]').forEach(b=>b.onclick=()=>{
        const target=catalogField(draft.definition_id,b.dataset.inspect);
        const before=item.values[target.id]||[];
        const incoming=cells.filter((_,n)=>row.targets[n].includes(target.id));
        const conflict=!target.multiple && incoming.length && (incoming.length>1 || (before.length && !sameCell(before[0],incoming[0])));
        const after=conflict ? [] : (target.multiple ? before.concat(incoming) : incoming.length ? incoming : before);
        const lines = ['当前值',...(before.length?before.map(c=>cellDisplay(target,c)):['空']),
          '拟写入后的完整值',...(conflict?['目标为单值，已有值或多个原值冲突。请调整去向。']:after.length?after.map(c=>cellDisplay(target,c)):['空'])];
        readPages(target.name,lines,display);
      });
      $('#org-add-field').onclick=()=>{
        const dirty=editorDirty;
        editorDirty=false;
        editDefinition(draft.definition_id,{
          chooseFields:true,
          onBack(){editorDirty=dirty;display();},
          onSaved(){
            editorDirty=true;
            const hasDecisions=Object.values(draft.rows).some(r=>r.targets.some(t=>t.length));
            if (!hasDecisions && source()) {
              draft.definition_revision=definition().revision;
              compare(id,index);
            } else draw();
          }
        });
      };
      $('#org-done').onclick=onCancel=draw;
      $('#org-prev').disabled=index===0;$('#org-next').disabled=index+1===cells.length;
      $('#org-prev').onclick=()=>compare(id,index-1);$('#org-next').onclick=()=>compare(id,index+1);
      $('#editor').querySelectorAll('[data-target]').forEach(b=>b.onchange=()=>{
        if(b.checked) targets.push(b.dataset.target);else targets.splice(targets.indexOf(b.dataset.target),1);
        selected.delete(id);editorDirty=true;display();
      });
    }
    display();
  }
  draw();
}
