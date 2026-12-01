'use strict';

function pickerCandidates(field) {
  if (field.kind === 'option') {
    return field.options.map(value => ({value, name: value, detail: '', search: value.toLocaleLowerCase()}));
  }
  if (field.kind === 'file') {
    return Object.values(db.files).map(file => ({
      value: file.id,
      name: file.title,
      detail: file.relative_path,
      search: [file.title, file.original_name, file.relative_path, file.id].join(' ').toLocaleLowerCase()
    }));
  }
  return Object.values(db.items)
    .filter(item => !field.onlyLists || item.kind === 'list')
    .filter(item => field.target === '*' || item.definition_id === field.target)
    .map(item => {
      const names = [
        ...Object.values(item.values || {}), ...Object.values(item.public_values || {}),
        ...(item.own_fields || []).map(field => field.values)
      ].flat().map(cell => cell.value).filter(v => typeof v === 'string');
      const detail = [db.definitions[item.definition_id]?.name, item.model, item.id.slice(0, 8)].filter(Boolean).join(' · ');
      return {
        value: item.id, name: item.name, detail,
        search: [item.name, item.id, item.model, detail, ...names].join(' ').toLocaleLowerCase()
      };
    });
}

function openValuePicker(field, cells, {state = {}, ownerId, onApply, onBack, onCreate}) {
  const isReference = field.kind === 'reference';
  const supportsRoles = isReference && !field.onlyLists;
  const previousDirty = editorDirty;
  const initial = cells.filter(cell => cell.value != null && cell.value !== '')
    .map(cell => ({value: cell.value, role: cell.role || ''}));
  let selected = copy(initial);
  let candidates = pickerCandidates(field);
  let byValue = new Map(candidates.map(candidate => [candidate.value, candidate]));
  let visible = [];
  let rowsPerPage = 1;
  let sizeObserver;
  const expandedNotes = new WeakSet();
  state.query ??= '';
  state.page ??= 0;
  state.selectedOnly ??= false;

  function applySelection() {
    sizeObserver?.disconnect();
    editorDirty = previousDirty || JSON.stringify(initial) !== JSON.stringify(selected);
    onApply(copy(selected));
  }

  function choose(value) {
    if (!field.multiple) {
      selected = [selected.find(cell => cell.value === value) || {value, role: ''}];
      applySelection();
      return;
    }
    if (!selected.some(cell => cell.value === value)) selected.push({value, role: ''});
    renderRows();
  }

  function filteredRows() {
    const query = state.query.trim().toLocaleLowerCase();
    if (!state.selectedOnly) {
      return candidates.filter(candidate => candidate.search.includes(query));
    }
    return selected.map((cell, index) => {
      const candidate = byValue.get(cell.value) || {value: cell.value, name: cell.value, detail: '', search: cell.value.toLocaleLowerCase()};
      return {...candidate, index, role: cell.role};
    }).filter(candidate => candidate.search.includes(query) || candidate.role.toLocaleLowerCase().includes(query));
  }

  function renderRows() {
    const rows = filteredRows();
    const pages = Math.max(1, Math.ceil(rows.length / rowsPerPage));
    state.page = Math.max(0, Math.min(state.page, pages - 1));
    const first = state.page * rowsPerPage;
    visible = rows.slice(first, first + rowsPerPage);
    const counts = new Map();
    for (const cell of selected) counts.set(cell.value, (counts.get(cell.value) || 0) + 1);
    $('#vp-rows').innerHTML = visible.map((row, index) => {
      const name = `<span class="vp-label" title="${esc([row.name, row.detail].filter(Boolean).join(' · '))}"><span>${esc(row.name)}</span><small>${esc(row.detail)}</small></span>`;
      if (state.selectedOnly) {
        let role = '';
        if (supportsRoles) {
          role = row.role || expandedNotes.has(selected[row.index])
            ? `<input data-role-row="${index}" aria-label="${esc(row.name)}的关联说明" value="${esc(row.role)}" maxlength="100">`
            : `<button data-note="${index}">添加说明</button>`;
        }
        const duplicate = supportsRoles && field.multiple ? `<button data-duplicate="${index}">再次选用</button>` : '';
        return `<div class="vp-row">${name}${role}${duplicate}<button data-remove="${index}">移除</button></div>`;
      }
      const count = counts.get(row.value) || 0;
      const self = isReference && row.value === ownerId;
      if (field.multiple) {
        return `<label class="vp-row"><input type="checkbox" data-choice="${index}" ${count ? 'checked' : ''} ${self && !count ? 'disabled' : ''}>${name}<small>${self ? '当前记录' : count > 1 ? '已选 '+count+' 次' : ''}</small></label>`;
      }
      return `<button type="button" data-single="${index}" class="vp-row" ${self ? 'disabled' : ''}>${name}<small>${self ? '当前对象' : count ? '已选用' : '选用'}</small></button>`;
    }).join('') || '<p class="vp-empty">没有匹配项</p>';
    $('#vp-count').textContent = rows.length + ' 项';
    $('#vp-page').textContent = (state.page + 1) + ' / ' + pages;
    $('#vp-prev').disabled = state.page === 0;
    $('#vp-next').disabled = state.page + 1 === pages;
    $('#vp-selected').textContent = state.selectedOnly ? '返回全部选项' : '查看已选（' + selected.length + '）';
    $('#vp-apply').textContent = selected.length ? '填入已选的 ' + selected.length + ' 项' : '留空并返回';
    $('#vp-selected').setAttribute('aria-pressed', String(state.selectedOnly));
  }

  function toggleView() {
    // Keep the lookup and the selected list independently searchable.
    [state.query, state.otherQuery] = [state.otherQuery || '', state.query];
    [state.page, state.otherPage] = [state.otherPage || 0, state.page];
    state.selectedOnly = !state.selectedOnly;
    $('#vp-search').value = state.query;
    renderRows();
  }

  function show() {
    const createButton = isReference && onCreate
      ? '<button id="vp-create">新建基础资料</button>'+(field.onlyLists ? '' : '<button id="vp-create-material">新建物料</button>') : '';
    dialog('选择' + field.name, `
      <div class="body value-picker">
        <div class="vp-toolbar"><input type="search" id="vp-search" class="choice-search" value="${esc(state.query)}" aria-label="搜索候选项" placeholder="搜索${esc(field.name)}"><button id="vp-selected"></button>${createButton}</div>
        <div id="vp-rows" aria-label="候选项"></div>
        <div class="vp-pager"><small id="vp-count"></small><button id="vp-prev">上一页</button><span id="vp-page"></span><button id="vp-next">下一页</button></div>
      </div>`, '<button id="vp-back">取消</button><button id="vp-apply" class="primary">填入所选项</button>');
    const area = $('#vp-rows');
    function fitRows() {
      rowsPerPage = Math.max(1, Math.floor(area.clientHeight / 38));
      renderRows();
    }
    fitRows();
    sizeObserver?.disconnect();
    if (typeof ResizeObserver !== 'undefined') {
      sizeObserver = new ResizeObserver(fitRows);
      sizeObserver.observe(area);
    }
    $('#vp-search').oninput = event => {
      state.query = event.target.value;
      state.page = 0;
      renderRows();
    };
    $('#vp-selected').onclick = toggleView;
    $('#vp-prev').onclick = () => { state.page--; renderRows(); };
    $('#vp-next').onclick = () => { state.page++; renderRows(); };
    area.oninput = event => {
      const index = event.target.dataset.roleRow;
      if (index !== undefined) selected[visible[index].index].role = event.target.value;
    };
    area.onchange = event => {
      const index = event.target.dataset.choice;
      if (index === undefined) return;
      const {value} = visible[index];
      if (event.target.checked) choose(value);
      else { selected = selected.filter(cell => cell.value !== value); renderRows(); }
      area.querySelector(`[data-choice="${index}"]`)?.focus();
    };
    area.onclick = event => {
      const button = event.target.closest('button');
      if (!button) return;
      if (button.dataset.note !== undefined) {
        const index = button.dataset.note;
        expandedNotes.add(selected[visible[index].index]);
        renderRows();
        area.querySelector(`[data-role-row="${index}"]`)?.focus();
        return;
      }
      if (button.dataset.single !== undefined) {
        choose(visible[button.dataset.single].value);
        return;
      }
      if (button.dataset.remove !== undefined) {
        selected.splice(visible[button.dataset.remove].index, 1);
        renderRows();
        return;
      }
      if (button.dataset.duplicate !== undefined) {
        const original = visible[button.dataset.duplicate];
        const additional = {value: original.value, role: ''};
        selected.splice(original.index + 1, 0, additional);
        expandedNotes.add(additional);
        // The new blank role might not match a search on the previous role.
        state.query = '';
        $('#vp-search').value = '';
        state.page = Math.floor((original.index + 1) / rowsPerPage);
        renderRows();
        area.querySelector(`[data-role-row="${(original.index + 1) % rowsPerPage}"]`)?.focus();
      }
    };
    onCancel = () => {
      sizeObserver?.disconnect();
      editorDirty = previousDirty;
      onBack();
    };
    $('#vp-back').onclick = onCancel;
    $('#vp-apply').onclick = applySelection;
    function createRecord(kind) {
      sizeObserver?.disconnect();
      editorDirty = previousDirty;
      onCreate(state.query.trim(), id => {
        candidates = pickerCandidates(field);
        byValue = new Map(candidates.map(candidate => [candidate.value, candidate]));
        if (id && byValue.has(id)) {
          if (field.multiple) selected.push({value: id, role: ''});
          else selected = [{value: id, role: ''}];
          applySelection();
        } else show();
      }, kind);
    }
    if ($('#vp-create')) {
      $('#vp-create').onclick = () => createRecord('list');
      if ($('#vp-create-material')) $('#vp-create-material').onclick = () => createRecord('material');
    }
    $('#vp-search').focus();
  }
  show();
}
