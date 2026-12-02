import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import vm from 'node:vm';

// Development dependency: jsdom. The shipped vault binary has no Node dependencies.
const { JSDOM } = createRequire(import.meta.url)('jsdom');
const staticDir = new URL('../static/', import.meta.url);
const index = await readFile(new URL('index.html', staticDir), 'utf8');
const scripts = await Promise.all(
  [...index.matchAll(/<script\s+src="\/([^"]+)"/g)].map(async ([, name]) =>
    new vm.Script(await readFile(new URL(name, staticDir), 'utf8'), { filename: name }))
);
const settle = () => new Promise(resolve => setImmediate(resolve));

function attribute(id, kind, options = {}) {
  return { id, name: id, kind, unit: '', target: '', multiple: false, options: [], revision: 1, ...options };
}

function definition(id, ids = []) {
  return { id, name: id, revision: 1, fields: ids.map(attribute_id => ({ attribute_id, required: false, visible: true })) };
}

function record(id, definition_id, values = {}, kind = 'material') {
  return { id, name: id, definition_id, kind, values, model: '', notes: '', unit: '个', container: false, quantities: {}, revision: 1, quantity: 0, code: id };
}

async function harness(seed = {}) {
  const dom = new JSDOM(index, { url: 'http://vault.test/', runScripts: 'outside-only', pretendToBeVisual: true });
  const { window } = dom;
  const { document } = window;
  // jsdom implements form controls and DOM events, but not the native top-layer dialog.
  Object.assign(window.HTMLDialogElement.prototype, {
    showModal() { this.open = true; },
    close() { this.open = false; }
  });
  const store = structuredClone({ items: {}, definitions: {}, attributes: {}, places: {}, files: {}, attachments: {}, public_fields: {}, ...seed });
  const posts = [];
  let failRefresh = false;
  let saved = 0;
  const response = data => ({ ok: true, status: 200, json: async () => structuredClone(data) });
  window.fetch = async (path, options) => {
    if (path === '/api/state' && options.method === 'GET') {
      if (failRefresh) throw Error('模拟刷新失败');
      return response(store);
    }
    if (path === '/api/public-fields' && options.method === 'PUT') {
      const body = JSON.parse(options.body);
      assert.deepEqual(body.expected, store.public_fields);
      posts.push({ path, body });
      store.public_fields = body.fields;
      return response({saved: true});
    }
    if (path === '/api/quantities' && options.method === 'PUT') {
      const body = JSON.parse(options.body);
      const item = store.items[body.item_id];
      assert.equal(body.revision, item.revision);
      posts.push({path, body});
      item.quantities = body.quantities;
      item.quantity = Object.values(body.quantities).reduce((a, b) => a + b, 0);
      item.revision++;
      return response(item);
    }
    const table = path.match(/^\/api\/(items|definitions|attributes|places)$/)?.[1];
    assert.ok(table, 'unexpected request ' + path);
    const body = JSON.parse(options.body);
    posts.push({ path, body });
    const id = body.id || 'created-' + (++saved);
    const value = { ...body, revision: body.revision + 1, id };
    store[table][id] = table === 'items'
      ? { ...record(id, value.definition_id), ...value, quantity: Object.values(value.quantities).reduce((a,b)=>a+b,0) }
      : value;
    return response(value);
  };
  const context = dom.getInternalVMContext();
  for (const script of scripts) script.runInContext(context);
  await settle();
  function el(selector) {
    const found = document.querySelector(selector);
    assert.ok(found, 'missing ' + selector + ' in ' + document.querySelector('#editor').textContent);
    return found;
  }
  function input(selector, value, event = 'input') {
    const field = el(selector);
    field.value = value;
    field.dispatchEvent(new window.Event(event, { bubbles: true }));
  }
  async function click(selector) {
    const button = el(selector);
    assert.ok(!button.disabled, 'disabled ' + selector);
    button.click();
    await settle();
  }
  return {
    window, document, store, posts, el, input, click,
    failRefresh() { failRefresh = true; },
    run: source => vm.runInContext(source, context),
    close: () => window.close()
  };
}

const cases = [];
function test(name, seed, exercise) { cases.push({ name, seed, exercise }); }

test('保存成功后刷新失败仅提交一次并关闭编辑器', {}, async h => {
  await h.click('[data-nav="attributes"]');
  await h.click('[data-do="new-attribute"]');
  h.input('#a-name', '系列');
  h.failRefresh();
  await h.click('#save');
  assert.equal(h.posts.length, 1);
  assert.equal(h.el('#editor').open, false);
  assert.equal(h.el('#error-title').textContent, '已保存，列表未更新');
});

test('保存断线时保留输入，重新联网只在手动提交时写入', {}, async h => {
  await h.click('[data-nav="attributes"]');
  await h.click('[data-do="new-attribute"]');
  h.input('#a-name', '系列');
  const original = h.window.fetch;
  let attempts = 0;
  h.window.fetch = async () => { attempts++; throw TypeError('offline'); };
  await h.click('#save');
  assert.equal(h.el('#error-message').textContent, '连接已断开');
  assert.equal(h.el('#a-name').value, '系列');
  assert.equal(h.el('#save').disabled, false);
  h.window.fetch = original;
  h.window.dispatchEvent(new h.window.Event('online'));
  await settle();
  assert.equal(attempts, 1);
  assert.equal(h.posts.length, 0);
  await h.click('#error-confirm');
  await h.click('#save');
  assert.equal(h.posts.length, 1);
});

test('上传响应中途断开时保留文件，再次上传显示服务端校验原因', {
  items: { a: record('a', '') }
}, async h => {
  h.run("uploadFile('a')");
  const file = new h.window.File(['sample'], '规格图.png');
  const input = h.el('#u-file');
  Object.defineProperty(input, 'files', { value: [file] });
  input.dispatchEvent(new h.window.Event('change'));
  let attempts = 0;
  h.window.fetch = async (path, options) => {
    attempts++;
    assert.equal(options.body, file);
    if (attempts === 1) return { ok: true, json: async () => { throw TypeError('disconnected'); } };
    return { ok: false, status: 400, json: async () => ({error: '目录名称无效'}) };
  };
  await h.click('#u-save');
  assert.equal(h.el('#error-message').textContent, '连接已断开');
  assert.equal(h.el('#u-file').files[0], file);
  assert.equal(h.el('#u-save').disabled, false);
  h.window.dispatchEvent(new h.window.Event('online'));
  await settle();
  assert.equal(attempts, 1);
  await h.click('#error-confirm');
  await h.click('#u-save');
  assert.equal(h.el('#error-message').textContent, '目录名称无效');
  assert.equal(attempts, 2);
});

test('保留版本冲突的状态码并释放提交锁', {}, async h => {
  h.window.fetch = async () => ({ ok: false, status: 409, json: async () => ({ error: 'version conflict' }) });
  await assert.rejects(h.run("api('/api/items','PUT',{})"), e => e.status === 409);
  assert.equal(h.run('saving'), false);
});

test('等待写入响应时防止重复提交', {}, async h => {
  let finish;
  h.window.fetch = () => new Promise(resolve => { finish = resolve; });
  const pending = h.run("api('/api/items','POST',{})");
  await assert.rejects(h.run("api('/api/items','POST',{})"), /正在保存/);
  finish({ ok: true, json: async () => ({ id: 'one' }) });
  await pending;
  assert.equal(h.run('saving'), false);
});

const board = definition('开发板', ['电压', '封装']);
board.fields[0].required = true;
const boardSeed = { definitions: { [board.id]: board }, attributes: {
  电压: attribute('电压', 'number'), 封装: attribute('封装', 'text')
} };

test('按种类新建、无搜索结果清除条件后保留种类', boardSeed, async h => {
  h.input('#def-filter', board.id, 'change');
  assert.equal(h.el('#actions [data-do="new-item"]').textContent, '新建开发板');
  h.input('#search', '不存在的物料');
  await h.click('[data-do="reset-list-filter"]');
  assert.equal(h.el('#search').value, '');
  assert.equal(h.el('#def-filter').value, board.id);
  await h.click('#content [data-do="new-item"]');
  assert.equal(h.el('#i-next').textContent, '填写属性值');
});

test('首次建档从物料草稿补建种类再返回', {}, async h => {
  await h.click('#content [data-do="new-item"]');
  h.input('#i-name', '我的开发板');
  await h.click('#i-new-kind');
  h.input('#d-name','开发板');
  await h.click('#d-next'); await h.click('#save');
  assert.equal(h.el('#i-name').value,'我的开发板');
  assert.equal(h.el('#i-next').textContent,'登记位置和数量');
});

test('物料与资料总览可先存未分类，从种类进入沿用所选种类', {
  definitions: {A: definition('A'), B: definition('B'), C: definition('C')}
}, async h => {
  for (const [view, kind] of [['items','B'], ['lists','C']]) {
    await h.click('[data-nav="' + view + '"]');
    await h.click('[data-do="new-item"]');
    assert.equal(h.el('#i-def').value, '');
    h.input('#i-name', '未分类样品');
    await h.click('#save');
    const uncategorized = h.posts.at(-1).body;
    assert.equal(uncategorized.definition_id, '');
    assert.equal(uncategorized.kind, view==='items' ? 'material' : 'list');
    await h.click('[data-do="back"]');
    await h.click('[data-do="new-item"]');
    h.input('#i-name', '草稿');
    h.input('#i-def', kind, 'change');
    assert.equal(h.el('#i-name').value, '草稿');
    assert.ok(!h.el('#i-next').disabled);
    await h.click('#cancel'); await h.click('#discard');
    h.input('#def-filter', kind, 'change');
    await h.click('[data-do="new-item"]');
    assert.equal(h.el('#i-def').value, kind);
    await h.click('#cancel');
  }
});

test('自定义本条布尔属性直接保存“否”，无需写入属性库',{},async h => {
  await h.click('[data-do="new-item"]');
  h.input('#i-name','待检板');
  await h.click('#i-add-own');
  await h.click('#i-own-new');
  h.input('#a-name','已点亮');
  h.input('#a-type','boolean','change');
  await h.click('#save');
  assert.equal(h.posts.length,0);
  h.input('[data-cell="0"]','false','change');
  await h.click('#save');
  assert.deepEqual(h.posts.map(p=>p.path),['/api/items']);
  const [field]=h.posts[0].body.own_fields;
  assert.equal(field.name,'已点亮');
  assert.equal(field.attribute.id,'');
  assert.equal(field.attribute.kind,'boolean');
  assert.equal(field.values[0].value,false);
});

test('任意种类的关联新建不继承主列表的种类', boardSeed, async h => {
  h.input('#def-filter', board.id, 'change');
  h.run("editItem(null, {definitionId:'*', name:'新记录'})");
  assert.equal(h.el('#i-def').value, '');
  assert.equal(h.el('#dialog-title').textContent, '新建记录');
  assert.equal(h.el('#i-name').value, '新记录');
});

test('公共字段设置和本条属性可在未分类时使用，归档资料与零值一起保存', {
  attributes:{alias:attribute('alias','text',{name:'别名'}), rpm:attribute('rpm','number',{name:'额定转速',unit:'rpm'})},
  items:{doc:record('doc','',{},'list'),other:record('other','')},
  places:{p:{id:'p',path:'A盒'}}
},async h => {
  await h.click('#common-settings');
  await h.click('[data-common="alias"]');
  await h.click('[data-show-common="alias"]');
  await h.click('#save-common');
  assert.deepEqual(h.store.public_fields,{alias:true});
  assert.ok(h.document.querySelector('#content thead').textContent.includes('别名'));

  await h.click('[data-do="new-item"]');
  h.input('#i-name','样机');
  await h.click('#i-references');
  h.input('#vp-search','doc');
  await h.click('[data-choice="0"]');
  await h.click('#vp-apply');
  await h.click('#i-add-own');
  h.input('#i-own-attribute','rpm','change');
  await h.click('#i-own-use');
  h.input('[data-cell="0"]','试制');
  h.input('[data-cell="1"]','0');
  await h.click('#i-next');
  h.input('#q-place','p','change');
  await h.click('#save');
  const record = h.posts.at(-1).body;
  assert.equal(record.definition_id,'');
  assert.deepEqual(record.references,['doc']);
  assert.equal(record.public_values.alias[0].value,'试制');
  assert.equal(record.own_fields[0].attribute.id,'rpm');
  assert.equal(record.own_fields[0].values[0].value,0);
  assert.deepEqual(record.quantities,{p:0});
  await h.click('[data-do="back"]');
  h.input('#search','试制');
  assert.equal(h.document.querySelectorAll('#content tbody tr').length,1);
  assert.match(h.el('#content').textContent,/样机/);
});

test('同一种类可分别登记物料和资料，两步建种类即可保存', {}, async h => {
  await h.click('[data-nav="definitions"]');
  await h.click('[data-do="new-definition"]');
  h.input('#d-name','样品');
  await h.click('#d-next');
  await h.click('#save');
  const [kind] = Object.values(h.store.definitions);
  assert.ok(!Object.hasOwn(kind,'kind'));
  for (const [action, recordKind] of [['browse-material','material'], ['browse-list','list']]) {
    await h.click('[data-nav="definitions"]');
    await h.click('[data-do="'+action+'"]');
    await h.click('[data-do="new-item"]');
    assert.equal(h.el('#i-def').value,kind.id);
    h.input('#i-name',recordKind);
    await h.click('#i-next');
    if (recordKind==='material') await h.click('#i-next');
    await h.click('#save');
    assert.equal(h.posts.at(-1).body.kind,recordKind);
    assert.equal(h.posts.at(-1).body.definition_id,kind.id);
    await h.click('[data-do="back"]');
    assert.equal(h.el('[data-do="item"]').textContent,recordKind);
  }
});

test('列显示不改变种类属性和必填规则', boardSeed, async h => {
  h.input('#def-filter', board.id, 'change');
  await h.click('[data-do="edit-columns"]');
  await h.click('[data-column="0"]');
  await h.click('#save');
  assert.deepEqual(h.posts[0].body.fields, [
    { attribute_id: '电压', visible: false, required: true }, board.fields[1]
  ]);
});

test('从物料列表点存放位置，只把选中位置的数量改为零', {
  definitions: {A:definition('A')},
  places: {p:{id:'p',path:'位置甲'}, q:{id:'q',path:'位置乙'}},
  items: {x:{...record('x','A'),quantities:{p:3,q:5},quantity:8}}
}, async h => {
  await h.click('[data-do="stock"]');
  await h.click('#next');
  await h.click('[data-do="edit-place-quantity"][data-id="q"]');
  assert.equal(h.el('#place-quantity').value, '5');
  h.input('#place-quantity','');
  await h.click('#save');
  assert.equal(h.posts.length,0);
  h.input('#place-quantity','0');
  await h.click('#save');
  assert.deepEqual(h.store.items.x.quantities,{p:3,q:0});
  assert.equal(h.store.items.x.quantity,3);
  assert.match(h.el('#content').textContent,/总数量：3/);
});

test('切换筛选属性清除不适用的上下限', boardSeed, async h => {
  h.input('#def-filter', board.id, 'change');
  await h.click('[data-do="filter-catalog"]');
  assert.ok(h.el('#c-min').disabled);
  h.input('#c-attr', '电压', 'change');
  assert.ok(!h.el('#c-min').disabled);
  h.input('#c-min', '5');
  h.input('#c-attr', '封装', 'change');
  assert.ok(h.el('#c-min').disabled);
  await h.click('#c-apply');
  assert.equal(h.run('catalogFilter.min'), '');
  assert.equal(h.run('catalogFilter.attribute'), '封装');
});

test('无效的范围上限不能静默存成无上限', {}, async h => {
  const upper = h.document.createElement('input');
  upper.dataset.rangeMax = '0';
  Object.defineProperty(upper, 'validity', { value: { badInput: true } });
  h.document.body.append(upper);
  assert.throws(() => h.run("collectCell({kind:'range'}, {value:'1'}, 0)"), /有效的范围上限/);
});

test('更换文件只更新自动生成的标题', {
  definitions: { 资料: definition('资料') }, items: { 芯片: record('芯片', '资料') }
}, async h => {
  h.run("uploadFile('芯片')");
  function choose(name) {
    Object.defineProperty(h.el('#u-file'), 'files', { configurable: true, value: [new h.window.File(['x'],name)] });
    h.el('#u-file').dispatchEvent(new h.window.Event('change', { bubbles: true }));
  }
  choose('A.pdf'); choose('B.pdf');
  assert.equal(h.el('#u-title').value, 'B');
  h.input('#u-title', '自定义中文名');
  choose('C.pdf');
  assert.equal(h.el('#u-title').value, '自定义中文名');
});

test('数量子表单保留父草稿并接受零值', { places: { p: { id: 'p', path: '抽屉' } } }, async h => {
  h.run("dialog('父表单','','');editorDirty=true;globalThis.resumed=0;globalThis.draft={name:'物料',quantities:{}};editQuantities(null,draft,()=>resumed++)");
  await h.click('#cancel');
  assert.equal(h.run('resumed'), 1);
  assert.equal(h.run('editorDirty'), true);
  h.run("editQuantities(null,draft,()=>resumed++)");
  h.input('#q-place', 'p', 'change');
  assert.ok(h.document.activeElement.matches('[data-q]'));
  await h.click('#save');
  assert.equal(h.run('resumed'), 2);
  assert.equal(h.run('draft.quantities.p'), 0);
  assert.equal(h.posts.length, 0);
});

export async function runFrontendTests() {
  const passed = [];
  for (const { name, seed, exercise } of cases) {
    const h = await harness(seed);
    try {
      await exercise(h);
      passed.push(name);
    } catch (error) {
      throw Error(name + ': ' + error.message, { cause: error });
    } finally { h.close(); }
  }
  return passed;
}


const manyOptions = Array.from({ length: 500 }, (_, i) => '厂商' + String(i + 1).padStart(4, '0'));

test('新建枚举、批量预览、搜索尾项和完整回读', {}, async h => {
  await h.click('[data-nav="attributes"]');
  await h.click('[data-do="new-attribute"]');
  h.input('#a-name', '测试厂商');
  h.input('#a-type', 'option', 'change');
  assert.equal(h.el('#a-name').value, '测试厂商');
  await h.click('#a-config');
  await h.click('#a-bulk');
  h.input('#a-import', manyOptions.concat('ACME, Inc.', manyOptions[0]).join('\r\n'));
  await h.click('#a-preview');
  assert.match(h.el('#editor').textContent, /重复/);
  assert.equal(h.posts.length, 0);
  await h.click('#a-import-apply');
  h.input('#cat-search', manyOptions.at(-1));
  assert.equal(h.el('[data-option-value]').value, manyOptions.at(-1));
  await h.click('#cat-back');
  h.input('#a-type', 'text', 'change');
  h.input('#a-type', 'option', 'change');
  await h.click('#a-config');
  await h.click('#save');
  assert.equal(h.posts.length, 1);
  assert.deepEqual(h.posts[0].body.options, [...manyOptions, 'ACME, Inc.']);
  const [stored] = Object.values(h.store.attributes);
  h.run("editAttribute(" + JSON.stringify(stored.id) + ")");
  await h.click('#a-config');
  h.input('#cat-search', 'ACME');
  assert.equal(h.el('[data-option-value]').value, 'ACME, Inc.');
});

test('种类向导返回保留基本资料并保存选中的属性规则', boardSeed, async h => {
  await h.click('[data-nav="definitions"]');
  await h.click('[data-do="new-definition"]');
  h.input('#d-name', '芯片');
  assert.equal(h.document.querySelector('#d-kind'), null);
  await h.click('#d-next');
  h.input('#cat-search', '封装');
  await h.click('[data-pick-attr]');
  await h.click('#d-rules');
  await h.click('[data-binding-required]');
  await h.click('#save');
  assert.equal(h.posts.length, 1);
  assert.equal(h.posts[0].body.name, '芯片');
  assert.deepEqual(h.posts[0].body.fields.map(({attribute_id, required}) => ({attribute_id,required})),
    [{attribute_id:'封装', required:true}]);
});

test('跨页搜索勾选 500 个枚举中的多个值，取消恢复父草稿', {
  attributes: { 规格: attribute('规格', 'option', { multiple: true, options: manyOptions }) }
}, async h => {
  h.run("globalThis.result = []; globalThis.back = false; globalThis.openOptions = () => openValuePicker(db.attributes['规格'],result,{onApply:cells=>{result=cells},onBack:()=>{back=true}});openOptions()");
  await h.click('[data-choice="0"]');
  await h.click('#vp-next');
  h.input('#vp-search', manyOptions.at(-1));
  await h.click('[data-choice="0"]');
  await h.click('#vp-selected');
  assert.equal(h.el('#vp-selected').textContent, '返回全部选项');
  assert.match(h.el('#vp-apply').textContent, /2/);
  await h.click('#vp-apply');
  assert.deepEqual(Array.from(h.run('result'), cell=>cell.value), [manyOptions[0], manyOptions.at(-1)]);
  h.run('openOptions()');
  await h.click('[data-choice="0"]');
  await h.click('#vp-back');
  assert.equal(h.run('back'), true);
  assert.deepEqual(Array.from(h.run('result'), cell=>cell.value), [manyOptions[0], manyOptions.at(-1)]);
});

const makerFields = {
  厂商: attribute('厂商', 'reference', { target: '厂商资料', multiple: true }),
  别名: attribute('别名', 'text', { multiple: true }),
  描述: attribute('描述', 'text')
};
const makerSeed = {
  attributes: makerFields,
  definitions: {
    开发板: definition('开发板',['描述','厂商']),
    厂商资料: definition('厂商资料'),
    其他物料: definition('其他物料',['描述'])
  },
  places: Object.fromEntries(['抽屉','柜子'].map(name=>[name,{id:name,name,path:name,model_id:null,parent_id:null,revision:1}]))
};

test('对象历史名称可搜索且相同实体可保留不同角色', {
  ...makerSeed, items: { m: record('m','厂商资料',{别名:[{value:'Old English Name',role:''}]}) }
}, async h => {
  h.run("globalThis.results=[];openValuePicker(db.attributes['厂商'],[],{onApply:rows=>{results=rows},onBack:()=>{}})");
  h.input('#vp-search','old english');
  await h.click('[data-choice="0"]');
  await h.click('#vp-selected');
  await h.click('[data-note="0"]');
  h.input('[data-role-row="0"]','芯片厂商');
  await h.click('[data-duplicate="0"]');
  // With no layout jsdom exposes one selection row per page.
  h.input('[data-role-row]:last-of-type','板卡厂商');
  await h.click('#vp-apply');
  assert.deepEqual(JSON.parse(h.run('JSON.stringify(results)')), [
    {value:'m',role:'芯片厂商'}, {value:'m',role:'板卡厂商'}
  ]);
});

test('物料参数与种类往返、快捷补厂商、登记零库存后一起保存', makerSeed, async h => {
  h.input('#def-filter','开发板','change');
  await h.click('[data-do="new-item"]');
  assert.equal(h.el('#i-def').value, '开发板');
  h.input('#i-name','演示板');
  await h.click('#i-next');
  h.input('[data-cell]','开发板描述');
  await h.click('#i-prev');
  h.input('#i-def','其他物料','change');
  assert.equal(h.el('#i-name').value,'演示板');
  await h.click('#i-next');
  assert.equal(h.el('[data-cell]').value,'开发板描述');
  await h.click('#i-prev');
  h.input('#i-def','开发板','change');
  await h.click('#i-next');
  await h.click('[data-pick-field="厂商"]');
  h.input('#vp-search','新厂商');
  await h.click('#vp-create');
  assert.equal(h.el('#i-name').value,'新厂商');
  assert.equal(h.el('#i-def').value,'厂商资料');
  await h.click('#i-next');
  await h.click('#save');
  assert.equal(h.posts.length,1);
  assert.equal(h.posts[0].body.name,'新厂商');
  assert.equal(h.el('[data-cell]').value,'开发板描述');
  await h.click('#i-next');
  for(const [place,quantity] of [['抽屉',0],['柜子',7]]) {
    h.input('#q-place',place,'change');
    assert.ok(h.document.activeElement.matches('[data-q]'));
    const quantities=h.document.querySelectorAll('[data-q]');
    quantities[quantities.length-1].value=String(quantity);
    quantities[quantities.length-1].dispatchEvent(new h.window.Event('input',{bubbles:true}));
  }
  await h.click('#i-next');
  assert.match(h.el('#editor').textContent,/演示板/);
  assert.equal(h.posts.length,1);
  await h.click('#save');
  assert.equal(h.posts.length,2);
  const payload=h.posts[1].body;
  assert.deepEqual(payload.quantities, {抽屉:0,柜子:7});
  assert.equal(payload.values['厂商'][0].value,Object.values(h.store.items).find(i=>i.name==='新厂商').id);
  assert.equal(payload.values['描述'][0].value,'开发板描述');
});
test('开发板分别选择芯片厂商和板厂，表格与筛选按字段区分', {
  attributes: {厂商:attribute('厂商','reference',{target:'企业'})},
  definitions: {企业:definition('企业')},
  items: {甲:record('甲','企业',{},'list'),乙:record('乙','企业',{},'list')}
}, async h => {
  await h.click('[data-nav="definitions"]');
  await h.click('[data-do="new-definition"]');
  h.input('#d-name','开发板');
  await h.click('#d-next');
  await h.click('[data-pick-attr="厂商"]');
  assert.equal(h.el('[data-pick-attr="厂商"]').textContent,'再次使用');
  await h.click('[data-pick-attr="厂商"]');
  h.input('[data-binding-label="0"]','芯片厂商');
  h.input('[data-binding-label="1"]','板厂');
  await h.click('#save');
  const kind = Object.values(h.store.definitions).find(d => d.name==='开发板');
  const [chip,board] = kind.fields.map(f => f.binding_id);
  assert.notEqual(chip,board);
  await h.click('[data-nav="items"]');
  h.input('#def-filter',kind.id,'change');
  await h.click('[data-do="new-item"]');
  h.input('#i-name','开发板一');
  await h.click('#i-next');
  for (const [id,name] of [[chip,'甲'],[board,'乙']]) {
    await h.click('[data-pick-field="'+id+'"]');
    h.input('#vp-search',name);
    await h.click('[data-single="0"]');
  }
  await h.click('#i-next'); await h.click('#i-next'); await h.click('#save');
  assert.deepEqual(h.posts.at(-1).body.values,{[chip]:[{value:'甲',role:''}],[board]:[{value:'乙',role:''}]});
  await h.click('[data-do="back"]');
  assert.equal(h.el('[data-attr="'+chip+'"]').textContent,'甲');
  assert.equal(h.el('[data-attr="'+board+'"]').textContent,'乙');
  await h.click('[data-do="filter-catalog"]');
  h.input('#c-attr',board,'change'); h.input('#c-text','甲'); await h.click('#c-apply');
  assert.equal(h.document.querySelector('[data-do="item"]'),null);
  await h.click('[data-do="filter-catalog"]');
  h.input('#c-attr',chip,'change'); await h.click('#c-apply');
  assert.equal(h.el('[data-do="item"]').textContent,'开发板一');
});
const organizedKind = definition('板卡');
organizedKind.fields = ['原厂商','芯片厂商','板厂'].map((label,index)=>({
  binding_id:'field'+index,attribute_id:'厂商',label,required:false,visible:true,retired:index===0
}));
const organizedSeed = {
  definitions:{板卡:organizedKind}, attributes:{厂商:attribute('厂商','text')},
  items:{甲:record('甲','板卡',{field0:[{value:'旧厂',role:''}],field2:[{value:'板厂乙',role:''}]})}
};

test('属性使用情况按记录去重，停用字段的历史值仍能查看',organizedSeed,async h=>{
  await h.click('[data-nav="attributes"]');
  assert.match(h.el('[data-do="usage"]').textContent,/1 个种类 · 1 条记录/);
  await h.click('[data-do="delete-attribute"]');
  assert.equal(h.posts.length,0);
  assert.equal(h.el('#editor').open,false);
  assert.match(h.el('#attribute-dependencies').textContent,/原厂商/);
  await h.click('[data-usage-owner="甲"][data-binding="field0"]');
  assert.match(h.el('#editor').textContent,/旧厂/);
  await h.click('#close');
  await h.click('#usage-next');
  await h.click('[data-usage-owner="甲"][data-binding="field2"]');
  await h.click('[data-step="basic"]');
  h.input('#i-name','改名');
  await h.click('#save');
  assert.deepEqual(h.posts.at(-1).body.values,h.store.items.甲.values);
  assert.equal(h.posts.at(-1).body.values.field0[0].value,'旧厂');
});

test('行尾删除可撤销到原状态，回收站可独立恢复',{attributes:{系列:attribute('系列','text',{status:'retired'})}},async h=>{
  await h.click('[data-nav="attributes"]');
  await h.click('[data-do="delete-attribute"]');
  assert.equal(h.store.attributes.系列.status,'trashed');
  assert.equal(h.el('#editor').open,false);
  await h.click('[data-do="undo-attribute"]');
  assert.equal(h.store.attributes.系列.status,'retired');
  await h.click('[data-do="delete-attribute"]');
  h.input('#attribute-scope','trashed','change');
  await h.click('[data-do="restore-attribute"]');
  assert.equal(h.store.attributes.系列.status,'active');
  assert.equal(h.document.querySelector('[data-do="undo-attribute"]'),null);
});

test('引用行的种类入口直接定位同属性的具体角色',organizedSeed,async h=>{
  await h.click('[data-nav="attributes"]');await h.click('[data-do="usage"]');
  await h.click('[data-usage-owner="板卡"][data-binding="field2"]');
  assert.equal(h.document.activeElement.value,'板厂');
});
test('逐项对照显示单值冲突，允许改选并保存草稿继续',organizedSeed,async h=>{
  const previous=h.window.fetch;
  h.window.fetch=async(path,options)=>{
    if(path!=='/api/organize/save') return previous(path,options);
    const draft=JSON.parse(options.body);
    draft.id='draft';draft.revision++;
    return {ok:true,json:async()=>draft};
  };
  await h.click('[data-nav="definitions"]');await h.click('[data-do="organize"]');await h.click('#org-new');
  h.input('#org-kind','板卡','change');h.input('#org-source','field0','change');await h.click('#org-start');
  await h.click('[data-match]');await h.click('[data-target="field2"]');await h.click('#org-done');
  assert.match(h.el('#editor').textContent,/目标单值冲突/);
  assert.equal(h.el('[data-batch]').disabled,true);
  await h.click('[data-match]');await h.click('[data-target="field2"]');await h.click('[data-target="field1"]');
  await h.click('[data-inspect="field1"]');await h.click('#close');
  await h.click('#org-done');await h.click('#org-save');await h.click('[data-resume]');
  await h.click('[data-batch]');assert.equal(h.el('#org-apply').disabled,false);
  assert.equal(h.store.items.甲.values.field0[0].value,'旧厂');
});

test('跨页选取未分类物料建类，提交所选字段并切换到新类', {
  items:{a:record('a',''),b:record('b','')}
},async h => {
  const original = h.window.fetch;
  const seen = [];
  h.window.fetch = async (path,options) => {
    if (!path.startsWith('/api/classify')) return original(path,options);
    const body = JSON.parse(options.body);
    seen.push({path,body});
    let result;
    if (path.endsWith('/preview')) {
      result={fields:[
        {key:'cap',name:'容量',kind:'number',unit:'nF',count:2,default:true},
        {key:'volt',name:'耐压',kind:'number',unit:'V',count:1,default:false}
      ],missing_required:[]};
    } else {
      const id=body.request_id;
      h.store.definitions[id]=definition(id,['cap','volt']);
      h.store.definitions[id].name=body.name;
      h.store.attributes.cap=attribute('cap','number',{name:'容量',unit:'nF'});
      h.store.attributes.volt=attribute('volt','number',{name:'耐压',unit:'V'});
      for (const i of Object.values(h.store.items)) i.definition_id=id;
      result={definition_id:id,item_ids:['a','b']};
    }
    return {ok:true,status:200,json:async()=>structuredClone(result)};
  };
  h.input('#def-filter','@uncategorized','change');
  await h.click('[data-pick="a"]');
  await h.click('#next');
  await h.click('[data-pick="b"]');
  await h.click('#classify-selection');
  assert.deepEqual(seen[0].body.items,[{id:'a',revision:1},{id:'b',revision:1}]);
  assert.equal(h.el('[data-promotion="cap"]').checked,true);
  h.input('#intake-kind-name','电容');
  if (!h.document.querySelector('[data-promotion="volt"]')) await h.click('#cat-next');
  assert.equal(h.el('[data-promotion="volt"]').checked,false);
  await h.click('[data-promotion="volt"]');
  await h.click('#create-kind-items');
  assert.equal(seen[1].path,'/api/classify');
  assert.deepEqual(seen[1].body.selected,['cap','volt']);
  assert.equal(seen[1].body.name,'电容');
  assert.equal(h.el('#def-filter').value,seen[0].body.request_id);
  assert.match(h.el('#content thead').textContent,/容量/);
  assert.match(h.el('#content thead').textContent,/耐压/);
});

test('MCP 接口页从服务发现读写工具，分组查看、搜索和分页', {version:'test-build'}, async h => {
  const methods = [];
  h.window.fetch = async (path, options) => {
    assert.equal(path, '/mcp');
    const packet = JSON.parse(options.body);
    methods.push(packet.method);
    if (packet.method === 'initialize') {
      assert.equal(packet.params.clientInfo.version,'test-build');
      return {ok:true, json:async () => ({result:{protocolVersion:'2025-03-26'}})};
    }
    assert.equal(options.headers['MCP-Protocol-Version'], '2025-03-26');
    if (packet.method === 'notifications/initialized') {
      assert.equal(packet.id, undefined);
      return {ok:true,status:202};
    }
    const tools = [
      {name:'list_public_fields', annotations:{readOnlyHint:true,title:'查公共字段'}},
      ...Array.from({length:30}, (_,i) => ({name:'write_'+i, description:'修改第 '+i+' 项',
        annotations:{readOnlyHint:false,title:'写工具 '+i}}))
    ];
    return {ok:true,json:async () => ({result:{tools}})};
  };
  await h.click('[data-nav="access"]');
  assert.deepEqual(methods, ['initialize', 'notifications/initialized', 'tools/list']);
  assert.match(h.el('#mcp-status').textContent, /已连接.*2025-03-26/);
  assert.match(h.el('#mcp-tools').textContent, /查询工具（1）写入工具（30）/);
  await h.click('#mcp-tools button:last-child');
  assert.ok(h.document.querySelectorAll('[data-tool-description]').length < 30);
  const initial = h.el('.cat-rows').textContent;
  await h.click('#cat-next');
  assert.notEqual(h.el('.cat-rows').textContent,initial);
  h.input('#cat-search','write_29');
  assert.equal(h.document.querySelectorAll('[data-tool-description]').length,1);
  await h.click('[data-tool-description]');
  assert.match(h.el('#editor').textContent,/修改第 29 项/);
  await h.click('#close');
  await h.click('#close-tools');
  await h.click('#mcp-tools button:first-child');
  assert.match(h.el('.cat-rows').textContent,/list_public_fields/);
});

test('非空种类按已核对版本批量迁至未分类，冲突后重新显示影响', {
  definitions:{dev:definition('dev')}, items:{a:record('a','dev')}
},async h => {
  const fallback = h.window.fetch;
  const calls = [];
  let previewCount = 0;
  h.window.fetch = async (path,options) => {
    const mock = data => ({ok:true,status:200,json:async () => data});
    if (path === '/api/definitions/removal-preview') {
      ++previewCount;
      assert.deepEqual(JSON.parse(options.body),{id:'dev'});
      const item_revisions = previewCount === 1 ? {a:1} : {a:1,b:2};
      return mock({id:'dev',name:'dev',revision:1,material_count:1,list_count:previewCount-1,
        value_field_count:1,item_revisions,blockers:[]});
    }
    if (path === '/api/definitions/remove') {
      const body = JSON.parse(options.body);
      calls.push(body);
      if (calls.length === 1) return {ok:false,status:409,json:async () => ({error:'成员已更改'})};
      delete h.store.definitions.dev;
      h.store.items.a.definition_id='';
      return mock({id:'dev',moved:[]});
    }
    return fallback(path,options);
  };
  await h.click('[data-nav="definitions"]');
  await h.click('[data-remove-kind="dev"]');
  assert.equal(calls.length,0);
  assert.match(h.el('#editor').textContent,/1 条物料 · 0 条基础资料/);
  assert.match(h.el('#remove-kind-confirm').textContent,/全部移到未分类/);
  await h.click('#remove-kind-confirm');
  assert.match(h.el('#editor').textContent,/1 条物料 · 1 条基础资料/);
  assert.match(h.el('#editor').textContent,/重新|更新/);
  await h.click('#remove-kind-confirm');
  assert.deepEqual(calls,[
    {id:'dev',revision:1,mode:'move_to_unclassified',item_revisions:{a:1}},
    {id:'dev',revision:1,mode:'move_to_unclassified',item_revisions:{a:1,b:2}}
  ]);
  assert.equal(h.el('#editor').open,false);
  assert.match(h.el('#content').textContent,/还没有种类/);
});

test('种类有引用时可查看依赖，无依赖空种类按空类移除', {
  definitions:{dev:definition('dev')},attributes:{maker:attribute('maker','reference')}
},async h => {
  const original=h.window.fetch;
  const calls=[];
  let blocked=true;
  h.window.fetch=async(path,options) => {
    if (!path.startsWith('/api/definitions/')) return original(path,options);
    if (path.endsWith('removal-preview')) {
      return {ok:true,json:async()=>({id:'dev',name:'dev',revision:5,material_count:0,list_count:0,
        item_revisions:{},value_field_count:0,blockers:blocked?[{kind:'attribute',id:'maker',name:'厂商'}]:[]})};
    }
    calls.push(JSON.parse(options.body));
    delete h.store.definitions.dev;
    return {ok:true,json:async()=>({id:'dev',moved:[]})};
  };
  await h.click('[data-nav="definitions"]');
  await h.click('[data-remove-kind]');
  assert.equal(h.document.querySelector('#remove-kind-confirm'),null);
  assert.match(h.el('#editor').textContent,/厂商/);
  await h.click('[data-blocker]');
  assert.equal(h.el('#dialog-title').textContent,'编辑属性');
  await h.click('#cancel');
  blocked=false;
  await h.click('[data-nav="definitions"]');
  await h.click('[data-remove-kind]');
  await h.click('#remove-kind-confirm');
  assert.deepEqual(calls,[{id:'dev',revision:5,mode:'if_empty'}]);
});

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  for (const name of await runFrontendTests()) console.log('ok', name);
}
