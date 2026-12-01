import { readFile } from 'node:fs/promises';
import vm from 'node:vm';
import assert from 'node:assert/strict';
import test from 'node:test';

const source = await readFile(new URL('../static/value-picker.js', import.meta.url), 'utf8');

// Drive the actual picker event handlers with a three-row viewport. The HTML
// strings verify that filtering and paging change the visible candidates.
function page(db = {definitions: {}, items: {}, files: {}}) {
  const nodes = new Map();
  const get = selector => nodes.get(selector);
  const context = vm.createContext({
    db, $: get, copy: structuredClone, esc: value => String(value ?? ''),
    editorDirty: false, onCancel: null,
    dialog(_title, body, actions) {
      nodes.clear();
      for (const [, id] of (body + actions).matchAll(/\bid="([^"]+)"/g)) {
        nodes.set('#' + id, {focus() {}, setAttribute() {}, querySelector() {}, clientHeight: 114});
      }
    }
  });
  vm.runInContext(source, context);
  return {
    get, context,
    open(field, initial, callbacks) { context.openValuePicker(field, initial, callbacks); },
    search(value) { get('#vp-search').oninput({target: {value}}); },
    check(index, checked = true) { get('#vp-rows').onchange({target: {checked, dataset: {choice: String(index)}}}); },
    rowButton(action, index) {
      get('#vp-rows').onclick({target: {closest: () => ({dataset: {[action]: String(index)}})}});
    }
  };
}

test('500 个候选跨页筛选，按勾选顺序回填，返回保留搜索', () => {
  const p = page();
  const state = {};
  const field = {kind: 'option', name: '封装', multiple: true, options: Array.from({length: 500}, (_, i) => 'PKG-' + i)};
  let result;
  p.open(field, [], {state, onApply: value => { result = value; }});
  p.get('#vp-next').onclick();
  assert.match(p.get('#vp-rows').innerHTML, /PKG-4/);
  p.check(1);
  p.search('PKG-499');
  p.check(0);
  assert.equal(p.get('#vp-selected').textContent, '查看已选（2）');
  p.get('#vp-selected').onclick();
  assert.match(p.get('#vp-rows').innerHTML, /PKG-4<.*PKG-499</s);
  p.get('#vp-selected').onclick();
  assert.equal(p.get('#vp-search').value, 'PKG-499');
  p.get('#vp-apply').onclick();
  assert.deepEqual(Array.from(result, cell => cell.value), ['PKG-4', 'PKG-499']);
});

test('引用按别名搜索，允许同一厂商多个角色，取消不改变原草稿', () => {
  const p = page({definitions:{k:{name:'厂商'}}, items:{
    a:{id:'a', name:'厂甲', definition_id:'k', values:{old:[{value:'Acme'}]}},
    b:{id:'b', name:'厂乙', definition_id:'k', values:{}}
  }, files:{}});
  const field = {name:'厂商', kind:'reference', target:'k', multiple:true};
  const initial = [{value:'a', role:'芯片厂'}];
  let saved, returned = false;
  const cb = {onBack: () => {returned = true;}, onApply: rows => {saved = rows;}};
  p.open(field, initial, cb);
  p.search('Acme'); assert.match(p.get('#vp-rows').innerHTML, /厂甲/); assert.doesNotMatch(p.get('#vp-rows').innerHTML, /厂乙/);
  p.get('#vp-selected').onclick();
  p.rowButton('duplicate', 0);
  p.get('#vp-rows').oninput({target:{dataset:{roleRow:'1'}, value:'板厂'}});
  p.get('#vp-apply').onclick();
  assert.deepEqual(Array.from(saved, x=>[x.value,x.role]), [['a','芯片厂'],['a','板厂']]);
  p.open(field, saved, cb);
  p.get('#vp-selected').onclick();
  p.rowButton('remove', 0);
  p.get('#vp-back').onclick();
  assert.equal(returned,true);
  assert.deepEqual(Array.from(saved, x=>x.role), ['芯片厂','板厂']);
  assert.equal(initial.length,1);
});

test('搜索不到厂商可快捷创建并返回当前字段，保留其他角色', () => {
  const db = {definitions:{k:{name:'厂商'}},items:{a:{id:'a',name:'厂甲',definition_id:'k',values:{}}},files:{}};
  const p = page(db);
  let result;
  p.open({kind:'reference',target:'k',name:'制造商',multiple:true},[{value:'a',role:'板厂'}],{
    onApply: rows=>{result=rows;},
    onCreate(query,resume) {
      assert.equal(query,'ACME');
      db.items.b={id:'b',name:query,definition_id:'k',values:{}};
      resume('b');
    }
  });
  p.search('ACME'); p.get('#vp-create').onclick();
  assert.deepEqual(Array.from(result, x=>[x.value,x.role]),[['a','板厂'],['b','']]);
});

test('文件通过原名搜索并直接选用，同名文件按 ID 区分', () => {
  const db = {items:{},definitions:{},files:{
    one:{id:'one',title:'规格书',original_name:'A1.pdf',relative_path:'芯片/规格书--one.pdf'},
    two:{id:'two',title:'规格书',original_name:'B2.pdf',relative_path:'电机/规格书--two.pdf'}
  }};
  const p = page(db);
  let result;
  p.open({kind:'file',name:'说明书',multiple:false},[],{onApply: rows=>{result=rows;}});
  p.search('b2.PDF'); p.rowButton('single',0);
  assert.equal(result[0].value,'two');
});

test('单选保留同一关联的旧说明，更换记录时清空说明', () => {
  const p = page({definitions:{k:{name:'种类'}}, items:{
    a:{id:'a',name:'同名记录',model:'A-1',definition_id:'k',values:{}},
    b:{id:'b',name:'同名记录',model:'B-2',definition_id:'k',values:{}}
  },files:{}});
  const field = {name:'来源',kind:'reference',target:'k',multiple:false};
  const original = [{value:'a',role:'旧说明'}];
  let result;
  const callbacks = {onApply: rows => {result=rows;}};
  p.open(field,original,callbacks);
  assert.match(p.get('#vp-rows').innerHTML,/A-1/);
  p.get('#vp-selected').onclick();
  assert.match(p.get('#vp-rows').innerHTML,/旧说明/);
  p.get('#vp-selected').onclick();
  p.rowButton('single',0);
  assert.equal(result[0].role,'旧说明');
  p.open(field,original,callbacks);
  p.rowButton('single',1);
  assert.equal(result[0].value,'b');
  assert.equal(result[0].role,'');
});
