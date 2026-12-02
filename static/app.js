'use strict';
const $=s=>document.querySelector(s), esc=v=>String(v??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const copy=v=>JSON.parse(JSON.stringify(v)), all=o=>Object.values(o), makeId=()=>{const b=crypto.getRandomValues(new Uint8Array(16));b[6]=(b[6]&15)|64;b[8]=(b[8]&63)|128;return [...b].map((x,i)=>([4,6,8,10].includes(i)?'-':'')+x.toString(16).padStart(2,'0')).join('')};
let db={files:{},attachments:{},attributes:{},definitions:{},items:{},places:{}},view='items',selected='',search='',quantityFilter='',page=0,detail=null,detailTab='overview',locationId=null,restoreFocus=null;
function btn(label,action,id='',primary=false){return `<button data-do="${action}" data-id="${esc(id)}" class="${primary?'primary':''}">${label}</button>`}
function link(label,action,id){return `<button class="link" data-do="${action}" data-id="${esc(id)}">${esc(label)}</button>`}
function msg(message, focus, title = '操作未完成') {
  const pages = textPages(String(message));
  let index = 0;
  restoreFocus = focus || document.activeElement;
  $('#error-title').textContent = title;
  const pager = $('#error-pager');
  function showPage() {
    $('#error-message').textContent = pages[index];
    pager.hidden = pages.length === 1;
    $('#error-position').textContent = (index + 1) + ' / ' + pages.length;
    $('#error-previous').disabled = index === 0;
    $('#error-next').disabled = index + 1 === pages.length;
  }
  $('#error-previous').onclick = () => { index--; showPage(); };
  $('#error-next').onclick = () => { index++; showPage(); };
  showPage();
  if (!$('#error').open) $('#error').showModal();
  $('#error-confirm').focus();
}
function closeError(){if($('#error').open)$('#error').close();if(restoreFocus?.isConnected)restoreFocus.focus()}
$('#error-confirm').onclick=closeError;$('#error').addEventListener('cancel',e=>{e.preventDefault();closeError()});
async function act(fn){try{return await fn()}catch(e){msg(e.status===409?'此记录已被其他操作修改，当前草稿仍保留。请先复制需要保留的内容，再取消编辑并刷新数据后重新编辑。\n'+e.message:e.message)}}
let saving=false, editorDirty=false;
function setSaving(active){saving=active;const controls=$('#editor').querySelectorAll('button,input,select,textarea');controls.forEach(el=>{if(active){el.dataset.wasDisabled=String(el.disabled);el.disabled=true}else if(el.dataset.wasDisabled!==undefined){el.disabled=el.dataset.wasDisabled==='true';delete el.dataset.wasDisabled}})}
async function writeOperation(write){if(saving)throw Error('正在保存，请稍候。');setSaving(true);try{return await write()}finally{setSaving(false)}}
async function requestJson(path, options) {
  const connectionError = options.method === 'GET' ? '无法连接服务，请检查连接。' : '连接已断开';
  let response;
  try {
    response = await fetch(path, options);
  } catch {
    throw Error(connectionError);
  }
  let result;
  try {
    result = await response.json();
  } catch (error) {
    if (error instanceof SyntaxError) throw Error('服务响应无法读取。');
    throw Error(connectionError);
  }
  if (!response.ok) {
    const error = Error(result?.error || '请求未完成');
    error.status = response.status;
    throw error;
  }
  return result;
}

function api(path, method = 'GET', body) {
  const request = () => requestJson(path, {
    method,
    headers: body ? {'Content-Type': 'application/json'} : {},
    body: body ? JSON.stringify(body) : undefined
  });
  return method === 'GET' ? request() : writeOperation(request);
}
async function completeSave(after){hide();if(after)after();try{await refresh()}catch(e){msg('数据已保存，请勿重复提交。列表暂未更新，请点击“刷新数据”。\n'+e.message,null,'已保存，列表未更新')}}

function dialog(title,body,actions){if(!$('#editor').open)editorDirty=false;$('#editor').innerHTML=`<h2 id="dialog-title">${esc(title)}</h2>${body}<div class="dialog-actions">${actions}</div>`;enhanceSelectors();if(!$('#editor').open)$('#editor').showModal();$('#editor').querySelector('input,select,button')?.focus()}
function hide(){if($('#editor').open)$('#editor').close()}
let onCancel=()=>hide();$('#editor').addEventListener('cancel',e=>{e.preventDefault();if(!saving)onCancel()});
function cancelEdit(){dialog('放弃未保存修改？','<div class="notice">当前填写的内容尚未保存。</div>','<button id="keep">继续编辑</button><button id="discard">放弃修改</button>')}
function cancelGuard(discard=hide){if(saving)return;if(!editorDirty){discard();return}const editor=$('#editor'),oldCancel=onCancel,nodes=[...editor.childNodes];nodes.forEach(n=>n.remove());cancelEdit();const resume=()=>{editor.replaceChildren(...nodes);onCancel=oldCancel;editor.querySelector('input,select,button')?.focus()};$('#keep').onclick=resume;$('#discard').onclick=discard;onCancel=resume}
$('#editor').addEventListener('input',e=>{if(!e.target.classList.contains('choice-search'))editorDirty=true});
$('#editor').addEventListener('change',e=>{if(!e.target.classList.contains('choice-search'))editorDirty=true});

async function refresh(){db=hydrateSnapshot(await api('/api/state'));render()}
function returnToDraft(id, onSaved) {
  // The child already has its own committed record. Refresh the list behind
  // the parent editor so cancelling the parent still shows the saved child.
  onSaved(id);
  render();
}
function navigate(next){intakeSelection.clear();view=next;detail=null;detailTab='overview';selected='';search='';page=0;locationId=null;catalogFilter={attribute:'',text:'',min:'',max:'',sort:'',direction:'asc'};render()}
function defs() {
  const rows = all(db.definitions).sort((a,b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
  const counts = new Map();
  for (const d of rows) counts.set(d.name, (counts.get(d.name) || 0) + 1);
  return rows.map(d => ({...d, caption: counts.get(d.name) > 1 ? d.name+' · '+d.id : d.name}));
}
function options(items,current,empty='请选择'){return `<option value="">${empty}</option>`+items.map(x=>`<option value="${esc(x.id)}" ${x.id===current?'selected':''}>${esc(x.caption || x.name)}</option>`).join('')}
function title(text,actions='',crumb=''){ $('#title').textContent=text;$('#crumb').textContent=crumb;$('#actions').innerHTML=actions}
function countPerPage(){
  const contentHeight = $('#content').clientHeight;
  const tabHeight = detail ? (['stock','files'].includes(detailTab) ? 120 : 52) : 0;
  return Math.max(1, Math.floor((contentHeight - 68 - tabHeight) / 48));
}
function pageData(rows){const size=countPerPage();page=Math.min(page,Math.max(0,Math.ceil(rows.length/size)-1));const start=page*size;$('#pager').innerHTML=`<span>共 ${rows.length} 项${rows.length?' · '+(start+1)+'—'+Math.min(start+size,rows.length):''}</span><button id="prev" ${page===0?'disabled':''}>上一页</button><span>${page+1} / ${Math.max(1,Math.ceil(rows.length/size))}</span><button id="next" ${start+size>=rows.length?'disabled':''}>下一页</button>`;$('#prev').onclick=()=>{page--;render()};$('#next').onclick=()=>{page++;render()};return rows.slice(start,start+size)}
function table(headers,rows,widths){return `<table><colgroup>${headers.map((_,i)=>`<col ${widths?.[i]?'style="width:'+widths[i]+'"':''}>`).join('')}</colgroup><thead><tr>${headers.map(h=>`<th>${h}</th>`).join('')}</tr></thead><tbody>${rows.join('')}</tbody></table>`}
function empty(text,extra=''){return `<div class="empty"><h3>${text}</h3>${extra}</div>`}
function valueText(field,cell){let value=field.kind==='reference'?(db.items[cell.value]?.name||'引用不可用'):field.kind==='boolean'?(cell.value?'是':'否'):String(cell.value);if(cell.role)value+=' · '+cell.role;if(field.unit)value+=' '+field.unit;return value}
function summary(item){const d=db.definitions[item.definition_id];return d?.fields.flatMap(f=>(item.values[f.id]||[]).map(c=>valueText(f,c))).slice(0,2).join(' / ')||item.model||'—'}
function render(){document.querySelectorAll('[data-nav]').forEach(b=>b.classList.toggle('active',b.dataset.nav===view));$('#pager').innerHTML='';$('#toolbar').innerHTML='';if(detail){renderDetail();return}
if(view==='items'||view==='lists') renderCatalogToolbar();
if(view==='definitions')renderKinds();if(view==='attributes')renderAttributes();
if(view==='places')renderPlaces();if(view==='access')renderMcpAccess()}

function renderMcpAccess() {
  title('MCP 接口');
  $('#content').innerHTML = `<div class="details">
    <div><small>MCP 服务地址</small><code>${esc(location.origin)}/mcp</code></div>
    <div><small>客户端连接类型</small>Streamable HTTP · 无需密钥</div>
    <div><small>连接状态</small><span id="mcp-status">正在连接…</span></div>
    <div><small>可用工具</small><span id="mcp-tools">—</span></div>
    </div><p>能连接该地址的客户端可查询和修改库存。</p>`;
  const status = $('#mcp-status'), tools = $('#mcp-tools');
  discoverMcpTools().then(result => {
    status.textContent = '已连接 · ' + result.version;
    tools.replaceChildren();
    for (const [label, readOnly] of [['查询',true], ['写入',false]]) {
      const group = result.tools.filter(tool => (tool.annotations?.readOnlyHint === true) === readOnly);
      const button = document.createElement('button');
      button.textContent = label + '工具（' + group.length + '）';
      button.disabled = !group.length;
      button.onclick = () => showMcpTools(label, group);
      tools.append(button);
    }
  }).catch(error => { status.textContent = '连接失败 · ' + error.message; });
}

function showMcpTools(label, tools) {
  const state = {page:0, query:'', reserveRows:1};
  function draw() {
    const needle = state.query.trim().toLowerCase();
    const filtered = tools.filter(tool =>
      [tool.name,tool.title,tool.annotations?.title,tool.description].some(value =>
        value?.toLowerCase().includes(needle)));
    const {visible, pager} = catalogPage(filtered,state);
    const rows = visible.map((tool, index) => {
      const title = tool.title || tool.annotations?.title || tool.name;
      return `<div class="cat-choice-row"><span title="${esc(title)}">${esc(title)}</span>
        <code>${esc(tool.name)}</code><button data-tool-description="${index}">说明</button></div>`;
    }).join('');
    dialog(label + '工具', `<section class="body catalog-sheet">
      <div class="cat-tools">${catalogSearch(state,'搜索工具名称或说明')}</div>
      <div class="cat-rows">${rows || '<p>没有匹配工具</p>'}</div>${pager}
      </section>`, '<button id="close-tools">关闭</button>');
    bindCatalogPage(state,draw);
    onCancel = hide;
    $('#close-tools').onclick = hide;
    $('#editor').querySelectorAll('[data-tool-description]').forEach(button => {
      const tool = visible[Number(button.dataset.toolDescription)];
      button.onclick = () => readPages(tool.title || tool.annotations?.title || tool.name,
        [tool.name + '\n' + (tool.description || '')], draw);
    });
  }
  draw();
}

async function discoverMcpTools() {
  const headers = {'Content-Type':'application/json', Accept:'application/json, text/event-stream'};
  async function send(message) {
    const response = await fetch('/mcp', {
      method:'POST', headers, body:JSON.stringify({jsonrpc:'2.0', ...message})
    });
    if (!response.ok) throw Error('HTTP ' + response.status);
    if (message.id === undefined) return;
    const packet = await response.json();
    if (packet.error) throw Error(packet.error.message);
    return packet.result;
  }
  const info = await send({id:1, method:'initialize', params:{
    protocolVersion:'2025-11-25', capabilities:{}, clientInfo:{name:'vault-web', version:db.version}
  }});
  headers['MCP-Protocol-Version'] = info.protocolVersion;
  await send({method:'notifications/initialized'});
  const {tools} = await send({id:2, method:'tools/list'});
  return {version:info.protocolVersion, tools};
}
function renderDetail() {
  const i = db.items[detail];
  if (!i) {detail=null;render();return;}
  const d = db.definitions[i.definition_id];
  const kindName = d?.name || '未分类';
  let actions = btn(i.kind === 'material' ? '编辑物料' : '编辑基础资料','edit-item',i.id);
  if (!d && Object.keys(db.definitions).length) actions += btn('加入已有种类','assign-kind',i.id);
  title(i.name,actions+btn('导出标签','label-item',i.id),kindName);
  $('#toolbar').innerHTML = btn('返回列表','back') + `<span class="badge">${i.container?'收纳盒型号':i.kind==='material'?'物料':'基础资料'}</span><span class="code">${esc(i.id)}</span>`;
  const tabs=[['overview','概览'],['values','参数'],['incoming','哪里用到了它'],...(i.kind==='material'?[['stock',i.container?'盒子清单':'存放']]:[]),['files','文件']];
  let html=`<div class="tabs">${tabs.map(([id,n])=>`<button data-tab="${id}" class="${id===detailTab?'active':''}">${n}</button>`).join('')}</div>`;
  if (detailTab === 'overview') html += intakeOverview(i,kindName);
  if (detailTab === 'values') html += intakeFieldTable(i);
if(detailTab==='stock'){if(i.container){const places=all(db.places).filter(p=>p.model_id===i.id);html+=`<div style="padding:12px 0">${btn('登记一个盒子','new-instance',i.id,true)}</div>`;html+=places.length?table(['收纳盒','所在位置',''],pageData(places).map(p=>`<tr><td>${link(p.name,'place',p.id)}</td><td>${esc(p.parent_id?db.places[p.parent_id]?.path:'根位置')}</td><td>${link('标签','label-place',p.id)}</td></tr>`)):empty('尚未登记收纳盒');}else{const stock=Object.entries(i.quantities);html+=`<div style="padding:12px 0">总数量：<b>${i.quantity} ${esc(i.unit)}</b> ${btn('修改各位置数量','quantities',i.id,true)}</div>`;html+=stock.length?table(['位置','数量','操作'],pageData(stock).map(([id,n])=>`<tr><td>${link(db.places[id]?.path||id,'place',id)}</td><td>${link(n+' '+i.unit,'edit-place-quantity',id)}</td><td>${link('位置标签','label-place',id)}</td></tr>`),['65%','20%','15%']):empty('尚无存放位置');}}
if(detailTab==='incoming')html+=incomingReferencesPanel(i.id);
if(detailTab==='files')html+=filesPanel(i);$('#content').innerHTML=html;document.querySelectorAll('[data-tab]').forEach(b=>b.onclick=()=>{detailTab=b.dataset.tab;page=0;render()});}
function renderPlaces(){const p=db.places[locationId];title(p?p.name:'收纳位置',(btn('新建位置','new-place','',true)+(p?btn('编辑位置','edit-place',p.id):''))+(p?btn('导出此位置标签','label-place',p.id):''),p?.model_id?'收纳盒':'收纳位置');$('#toolbar').innerHTML=btn('全部位置','root')+(p?btn('上一级','parent')+`<span class="truncate">${esc(p.path)}</span>`:'')+(p?.model_id?link('所属型号：'+db.items[p.model_id]?.name,'item',p.model_id):'');const children=all(db.places).filter(x=>x.parent_id===(locationId||null)).map(x=>({kind:'place',value:x}));const items=p?all(db.items).filter(i=>Object.hasOwn(i.quantities,p.id)).map(i=>({kind:'item',value:i})):[];const rows=[...children,...items];$('#content').innerHTML=rows.length?table(['对象','类型','当前层信息',''],pageData(rows).map(r=>{const o=r.value;return r.kind==='place'?`<tr><td>${link(o.name,'place',o.id)}</td><td>${o.model_id?'收纳盒':'位置'}</td><td>${o.model_id?esc(db.items[o.model_id]?.name):all(db.places).filter(x=>x.parent_id===o.id).length+' 个下级位置'}</td><td>${link('进入','place',o.id)}</td></tr>`:`<tr><td>${link(o.name,'item',o.id)}</td><td>物料</td><td>${o.quantities[p.id]} ${esc(o.unit)} · 直接存放</td><td>${link('详情','item',o.id)}</td></tr>`}),['35%','15%','35%','15%']):empty('当前层没有对象',btn('新建位置','new-place','',true));}
function itemPayload(i){return {id:i.id||'',name:i.name,kind:i.kind,definition_id:i.definition_id||'',own_fields:copy(i.own_fields||[]),public_values:copy(i.public_values||{}),references:copy(i.references||[]),model:i.model||'',unit:i.unit||'个',notes:i.notes||'',container:!!i.container,values:copy(i.values||{}),quantities:copy(i.quantities||{}),revision:i.revision||0}}
function editQuantities(id,draft,done){let applied=false;if(done){const resume=done,parentDirty=editorDirty;editorDirty=false;done=()=>{editorDirty=parentDirty||applied;resume()}}const i=draft||db.items[id],rows=Object.entries(i.quantities).map(([id,n])=>({id,n}));let p=0;function take(){document.querySelectorAll('[data-q]').forEach(e=>{rows[+e.dataset.q].n=e.value})}function draw(){dialog('编辑存放数量 · '+i.name,`<div class="body"><p class="muted">填写当前位置的实际数量，允许为 0。保存时一次更新全部位置。</p><table class="fieldrows"><tbody>${rows.slice(p*3,p*3+3).map((r,n)=>`<tr><td>${esc(db.places[r.id]?.path)}</td><td style="width:140px"><input data-q="${p*3+n}" type="number" min="0" max="1000000000" step="1" value="${esc(r.n)}"></td><td style="width:76px"><button data-q-remove="${p*3+n}">移除</button></td></tr>`).join('')}</tbody></table><div class="inline"><select id="q-place">${options(all(db.places).filter(x=>!rows.some(r=>r.id===x.id)).map(x=>({...x,name:x.path})),'','添加已有位置…')}</select><button id="q-create-place">新建收纳位置</button></div><div class="subpager"><button id="qp" ${!p?'disabled':''}>上一页</button><span>${p+1} / ${Math.max(1,Math.ceil(rows.length/3))}</span><button id="qn" ${(p+1)*3>=rows.length?'disabled':''}>下一页</button></div></div>`,`<button id="cancel">取消</button><button id="save" class="primary">${done?'使用这些数量':'保存数量'}</button>`);onCancel=()=>{if(done){take();cancelGuard(done);return}cancelGuard()};$('#cancel').onclick=onCancel;$('#qp').onclick=()=>{take();p--;draw()};$('#qn').onclick=()=>{take();p++;draw()};function addLocation(placeId) {
  editorDirty = true;
  rows.push({id: placeId, n: 0});
  p = Math.floor((rows.length - 1) / 3);
  draw();
}
bindStockLocation(placeId => { take(); addLocation(placeId); return true; });
$('#q-create-place').onclick = () => {
  take();
  editPlace(undefined, undefined, {onBack: draw, onSaved: placeId => {
    addLocation(placeId);
    focusAddedQuantity();
  }});
};document.querySelectorAll('[data-q-remove]').forEach(b=>b.onclick=()=>{take();editorDirty=true;rows.splice(+b.dataset.qRemove,1);p=Math.min(p,Math.max(0,Math.ceil(rows.length/3)-1));draw()});$('#save').onclick=()=>act(async()=>{take();if(rows.some(r=>String(r.n).trim()===''||!Number.isSafeInteger(Number(r.n))||Number(r.n)<0||Number(r.n)>1e9))throw Error('数量请输入 0～1,000,000,000 的整数。');const quantities=Object.fromEntries(rows.map(r=>[r.id,Number(r.n)]));if(done){draft.quantities=quantities;applied=true;done();return}await api('/api/quantities','PUT',{item_id:id,revision:i.revision,quantities});await completeSave()})}draw()}
function readPages(title,lines,back=hide){lines=lines.flatMap(textPages);let p=0;function draw(){dialog(title,`<div class="body"><p style="white-space:pre-wrap;overflow-wrap:anywhere">${esc(lines[p]||'未填写')}</p></div>`,`<button id="rp" ${!p?'disabled':''}>上一页</button><span>${p+1} / ${Math.max(1,lines.length)}</span><button id="rn" ${p+1>=lines.length?'disabled':''}>下一页</button><button id="close">关闭</button>`);onCancel=back;$('#close').onclick=back;$('#rp').onclick=()=>{p--;draw()};$('#rn').onclick=()=>{p++;draw()}}draw()}
async function labels(kind,id){const result=await api('/api/labels','POST',{targets:[{kind,id}]});const url=URL.createObjectURL(new Blob([JSON.stringify(result,null,2)],{type:'application/json'}));const a=document.createElement('a');a.href=url;a.download='inventory-labels.json';a.click();setTimeout(()=>URL.revokeObjectURL(url),1000)}
document.addEventListener('click',e=>{const b=e.target.closest('[data-do]');if(!b)return;const id=b.dataset.id;act(async()=>{switch(b.dataset.do){case'assign-kind':classifyIntoExisting(db.items[id]);break;case'view-references':viewGeneralReferences(db.items[id]);break;case'organize':organizeList();break;case'usage':showUsage(id);break;case'delete-attribute':await deleteAttribute(id);break;case'undo-attribute':if(lastRemoval?.id===id)await setAttributeStatus(db.attributes[id],lastRemoval.previous);break;case'restore-attribute':await setAttributeStatus(db.attributes[id],'active');break;case'retire-attribute':retireAttribute(id);break;case'clear-field':clearField(detail,id);break;case'upload-file':uploadFile(id);break;case'attach-file':attachFile(id);break;case'download-file':await downloadFile(id);break;case'new-attribute':editAttribute();break;case'edit-attribute':editAttribute(id);break;case'filter-catalog':filterCatalog();break;case'browse-material':case'browse-list':navigate(b.dataset.do==='browse-material'?'items':'lists');selected=id;detail=null;page=0;catalogFilter={attribute:'',text:'',min:'',max:'',sort:'',direction:'asc'};render();break;case'reset-list-filter':search='';quantityFilter='';catalogFilter={attribute:'',text:'',min:'',max:'',sort:'',direction:'asc'};page=0;render();break;case'new-item':editItem();break;case'edit-item':editItem(id);break;case'stock':detail=id;detailTab='stock';page=0;render();break;case'item':detail=id;detailTab='overview';page=0;render();break;case'back':detail=null;page=0;render();break;case'new-definition':editDefinition();break;case'edit-definition':editDefinition(id);break;case'edit-columns':editColumns(id);break;case'new-place':editPlace();break;case'edit-place':editPlace(id);break;case'new-instance':editPlace(null,id);break;case'place':view='places';detail=null;locationId=id;page=0;render();break;case'root':locationId=null;page=0;render();break;case'parent':locationId=db.places[locationId]?.parent_id;page=0;render();break;case'quantities':editQuantities(id);break;case'edit-place-quantity':editPlaceQuantity(db.items[detail],id);break;case'label-item':await labels('item',id);break;case'label-place':await labels(db.places[id].model_id?'container':'place',id);break;case'notes':readPages('备注',db.items[id].notes.match(/[\s\S]{1,300}/g)||[]);break;case'view-field':viewCells(detail,id,b.dataset.scope);break}})});
document.querySelectorAll('[data-nav]').forEach(b=>b.onclick=()=>navigate(b.dataset.nav));window.addEventListener('resize',()=>{if(!$('#editor').open)render()});
$('#reload').onclick=()=>act(refresh);
act(refresh);

function editPlaceQuantity(item, placeId) {
  const place = db.places[placeId];
  const current = item.quantities[placeId];
  dialog('修改数量 · ' + item.name, `<div class="body">
    <p>${esc(place.path)}</p><label>数量（${esc(item.unit)}）
    <input id="place-quantity" type="number" required min="0" max="1000000000" step="1" value="${current}"></label>
    </div>`, '<button id="cancel">取消</button><button id="save" class="primary">保存数量</button>');
  const input = $('#place-quantity');
  input.focus();
  input.select();
  onCancel = () => cancelGuard();
  $('#cancel').onclick = onCancel;
  $('#save').onclick = () => act(async () => {
    if (!input.reportValidity()) return;
    const quantities = {...item.quantities, [placeId]: input.valueAsNumber};
    await api('/api/quantities', 'PUT', {item_id: item.id, revision: item.revision, quantities});
    await completeSave();
  });
}

function enhanceSelectors(){
  const selectors=$('#editor').querySelectorAll('[data-searchable],#d-attribute,#a-target,#af-file,#p-parent,#p-model,#q-place');
  selectors.forEach(select=>{
    const candidates=[...select.options];const input=document.createElement('input');input.type='search';input.placeholder='搜索候选项';input.setAttribute('aria-label','搜索候选项');input.className='choice-search';select.before(input);
    input.oninput=()=>{
      const term=input.value.trim().toLocaleLowerCase(),selectedValue=select.value;
      const filtered=candidates.filter(option=>{
        const item=db.items[option.value];const extra=item?Object.values(item.values||{}).flat().map(c=>typeof c.value==='string'?c.value:'').join(' '):'';
        return !option.value||option.value===selectedValue||(option.textContent+' '+extra).toLocaleLowerCase().includes(term);
      });select.replaceChildren(...filtered);select.value=selectedValue;
    };
  });
}

function focusAddedQuantity() {
  const inputs = document.querySelectorAll('#editor [data-q]');
  const quantity = inputs[inputs.length - 1];
  if (quantity) {
    quantity.focus();
    quantity.select();
  }
}

function bindStockLocation(addToDraft) {
  const select = $('#q-place');
  select.onchange = () => {
    const placeId = select.value;
    if (!placeId) return;
    if (addToDraft(placeId)) focusAddedQuantity();
    else select.value = '';
  };
}
