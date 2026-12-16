// Keep host state, form values and change handlers on the existing selects.
// Only enhance the composer and destination controls, never request forms.
export function setupPickers(icon) {
  if (!HTMLElement.prototype.showPopover) return
  for (const select of document.querySelectorAll('#choices select, #targets select')) {
    setupPicker(select, icon)
  }
}

function setupPicker(select, icon) {
  const name = select.getAttribute('aria-label')
  const model = select.id === 'model'
  const trigger = document.createElement('button')
  trigger.id = select.id + '-picker'
  trigger.type = 'button'
  trigger.className = 'picker'
  trigger.setAttribute('aria-haspopup', 'listbox')
  trigger.setAttribute('aria-expanded', 'false')

  const popup = document.createElement('div')
  popup.className = 'picker-popup'
  popup.popover = 'auto'
  const list = document.createElement('div')
  list.id = trigger.id + '-options'
  list.setAttribute('role', 'listbox')
  list.setAttribute('aria-label', name)
  trigger.setAttribute('aria-controls', list.id)
  const focus = model ? document.createElement('input') : list
  if (model) {
    const search = document.createElement('label')
    focus.placeholder = 'Search models'
    focus.setAttribute('aria-label', focus.placeholder)
    focus.setAttribute('role', 'combobox')
    focus.setAttribute('aria-controls', list.id)
    focus.setAttribute('aria-expanded', 'true')
    focus.autocomplete = 'off'
    focus.oninput = render
    search.append(icon('search'), focus)
    popup.append(search)
  } else list.tabIndex = -1
  popup.append(list)
  select.classList.add('picker-source')
  select.after(trigger, popup)

  function label(option, menu) {
    const nodes = []
    if (select.id === 'project' && menu) {
      const badge = document.createElement('span')
      badge.className = 'picker-badge'
      badge.setAttribute('aria-hidden', 'true')
      badge.textContent = option.label.trim().split(/\s+/).slice(0,2)
        .map(word => Array.from(word)[0]).join('').toUpperCase()
      nodes.push(badge)
    } else if (select.id === 'project') nodes.push(icon('folder'))
    else if (select.id === 'checkout') nodes.push(icon('git-branch'))
    else if (select.id === 'provider' || model && menu) {
      const provider = (model ? document.getElementById('provider').value : option?.value || '').toLowerCase()
      if (['codex','claude','opencode'].includes(provider)) nodes.push(icon(provider))
    }
    const text = document.createElement('span')
    text.textContent = option?.label || name
    nodes.push(text)
    return nodes
  }

  function sync() {
    trigger.hidden = select.hidden
    trigger.disabled = select.disabled || !select.length
    const current = select.selectedOptions[0]
    trigger.setAttribute('aria-label', current ? name + ', ' + current.label : name)
    trigger.replaceChildren(...label(current, false), icon('chev-down'))
    if ((trigger.hidden || trigger.disabled) && popup.matches(':popover-open')) popup.hidePopover()
  }
  select.addEventListener('change', sync)
  select.addEventListener('picker-sync', sync)
  new MutationObserver(changes => {
    sync()
    if (popup.matches(':popover-open') && changes.some(change => change.type === 'childList')) render()
  }).observe(select, {attributes:true, attributeFilter:['hidden','disabled'], childList:true})
  sync()

  let active
  function highlight(row) {
    active?.classList.remove('highlight')
    active = row
    if (!row) return focus.removeAttribute('aria-activedescendant')
    row.classList.add('highlight')
    focus.setAttribute('aria-activedescendant', row.id)
    row.scrollIntoView({block:'nearest'})
  }
  function render() {
    const query = model ? focus.value.toLowerCase().trim() : ''
    list.replaceChildren()
    for (const option of select.options) {
      if (option.disabled || option.hidden || !option.label.toLowerCase().includes(query)) continue
      const row = document.createElement('div')
      row.id = list.id + '-' + option.index
      row.setAttribute('role', 'option')
      row.setAttribute('aria-selected', option.selected)
      row.append(...label(option, true))
      if (option.selected) row.append(icon('check'))
      row.onpointermove = e => {
        if (e.pointerType === 'mouse' && active !== row) highlight(row)
      }
      row.onclick = () => {
        popup.hidePopover()
        trigger.focus()
        if (option.selected || option.parentNode !== select) return
        select.selectedIndex = option.index
        select.dispatchEvent(new Event('change', {bubbles:true}))
      }
      list.append(row)
    }
    if (!list.childElementCount) list.textContent = 'No matches'
    place()
    highlight(model ? null : list.querySelector('[aria-selected=true]') || list.firstElementChild)
  }

  // Keep the menu against its trigger, including above the on-screen keyboard.
  function place() {
    const rect = trigger.getBoundingClientRect()
    if (!rect.width) return popup.hidePopover()
    const viewport = window.visualViewport
    const top = viewport?.offsetTop || 0
    const bottom = top + (viewport?.height || innerHeight)
    const above = rect.top - top
    const below = bottom - rect.bottom
    const up = above >= below || above > popup.scrollHeight + 14
    popup.style.maxHeight = Math.max(0, (up ? above : below) - 12) + 'px'
    const x = select.id === 'checkout' ? rect.right - popup.offsetWidth : rect.left
    popup.style.left = Math.max(8, Math.min(x, innerWidth - popup.offsetWidth - 8)) + 'px'
    popup.style.top = (up ? rect.top - popup.offsetHeight - 4 : rect.bottom + 4) + 'px'
  }
  trigger.popoverTargetElement = popup
  trigger.onclick = event => {
    event.preventDefault()
    if (popup.matches(':popover-open')) return popup.hidePopover()
    popup.showPopover({source:trigger})
    trigger.setAttribute('aria-expanded', 'true')
    if (model) focus.value = ''
    render()
    focus.focus({preventScroll:true})
    window.addEventListener('resize', place)
    window.visualViewport?.addEventListener('resize', place)
  }
  popup.onbeforetoggle = e => {
    if (e.newState !== 'closed') return
    trigger.setAttribute('aria-expanded', 'false')
    window.removeEventListener('resize', place)
    window.visualViewport?.removeEventListener('resize', place)
  }
  new ResizeObserver(() => {
    if (popup.matches(':popover-open')) place()
  }).observe(trigger)
  trigger.onkeydown = e => {
    if (['ArrowUp','ArrowDown'].includes(e.key)) {
      e.preventDefault()
      trigger.click()
    }
  }
  popup.onfocusout = e => {
    if (e.relatedTarget && !popup.contains(e.relatedTarget) && e.relatedTarget !== trigger) popup.hidePopover()
  }
  popup.onmousedown = e => {
    if (e.target !== focus) e.preventDefault()
  }
  popup.onkeydown = e => {
    if (e.isComposing) return
    let next
    switch (e.key) {
      case 'ArrowUp': next = active?.previousElementSibling || list.lastElementChild; break
      case 'ArrowDown': next = active?.nextElementSibling || list.firstElementChild; break
      case 'Home': if (model) return; next = list.firstElementChild; break
      case 'End': if (model) return; next = list.lastElementChild; break
      case ' ': if (model) return; active?.click(); break
      case 'Enter': (active || list.firstElementChild)?.click(); break
      case 'Escape': popup.hidePopover(); trigger.focus(); break
      case 'Tab': popup.hidePopover(); trigger.focus(); return
      default: return
    }
    e.preventDefault()
    e.stopPropagation()
    if (next) highlight(next)
  }
}
