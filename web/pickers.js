import {across,addProject} from './scope.js'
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
  const destination = select.id === 'project' || select.id === 'checkout'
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
  const focus = list
  list.tabIndex = -1
  popup.append(list)
  select.classList.add('picker-source')
  select.after(trigger, popup)

  function label(option, menu) {
    const nodes = []
    if (select.id === 'project') {
      const mark = icon(option?.value===addProject?'plus':option?.value===across?across:option?.value === '' ? 'home' : option?.dataset.symbol || 'folder')
      if (option?.dataset.color) mark.dataset.color = option.dataset.color
      nodes.push(mark)
    } else if (select.id === 'checkout') nodes.push(icon(menu && !option.value ? 'panel-right' : 'git-branch'))
    else if (select.id === 'provider') {
      const provider = (option?.value || '').toLowerCase()
      if (['codex','claude','opencode'].includes(provider)) nodes.push(icon(provider))
    }
    const text = document.createElement('span')
    text.textContent = option?.label || name
    if(!menu&&select.id==='project'&&option?.value===across)text.textContent=scopeLabel()
    nodes.push(text)
    return nodes
  }

  function scopeLabel(){
    return select.dataset.count==='1'?'1 worktree':select.dataset.count+' worktrees'
  }

  function sync() {
    trigger.hidden = select.hidden
    trigger.disabled = select.disabled || !select.length
    const current = select.selectedOptions[0]
    trigger.setAttribute('aria-label', current ? name + ', ' + (select.id==='project'&&current.value===across?scopeLabel():current.label) : name)
    trigger.replaceChildren(...label(current, false), icon('chev-down'))
    if ((trigger.hidden || trigger.disabled) && popup.matches(':popover-open')) popup.hidePopover()
  }
  select.addEventListener('change', sync)
  select.addEventListener('picker-sync', sync)
  new MutationObserver(changes => {
    sync()
    if (popup.matches(':popover-open') && changes.some(change => change.type === 'childList')) render(active?.optionValue)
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
  function render(preferred) {
    let retained
    list.replaceChildren()
    for (const option of select.options) {
      if (option.disabled || option.hidden) continue
      const row = document.createElement('div')
      if (select.id === 'project' && option.value === '') row.className = 'no-project'
      if(select.id==='project'&&[across,addProject].includes(option.value))row.className='project-action '+(option.value===across?'across':'add-project')
      row.id = list.id + '-' + option.index
      row.optionValue=option.value
      if(destination)row.optionLabel=option.label
      if(option.value===preferred)retained=row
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
        if (option.parentNode !== select || option.selected && !(select.id==='project'&&option.value===across)) return
        select.selectedIndex = option.index
        select.dispatchEvent(new Event('change', {bubbles:true}))
      }
      list.append(row)
    }
    if (!list.childElementCount) list.textContent = 'No matches'
    place()
    highlight(retained || list.querySelector('[aria-selected=true]') || list.firstElementChild)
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
    // Home opens below the tray when it fits, matching the native anchors.
    const gap = 4
    // The popup itself shrinks to fit. Measure the full list so reopening or
    // resizing a tall menu cannot flip it to the more constrained side.
    const needed=list.scrollHeight+gap+10
    const up = destination ? below < needed && above > below
                           : above >= below || above > needed
    popup.style.maxHeight = Math.max(0, (up ? above : below) - gap - 8) + 'px'
    const x = select.id === 'checkout' ? rect.right - popup.offsetWidth : rect.left
    popup.style.left = Math.max(8, Math.min(x, innerWidth - popup.offsetWidth - 8)) + 'px'
    popup.style.top = (up ? rect.top - popup.offsetHeight - gap : rect.bottom + gap) + 'px'
  }
  trigger.popoverTargetElement = popup
  trigger.onclick = event => {
    event.preventDefault()
    if(select.dataset.scoped==='true')return select.dispatchEvent(new Event('scope-open'))
    if (popup.matches(':popover-open')) return popup.hidePopover()
    prefix=''
    popup.showPopover({source:trigger})
    trigger.setAttribute('aria-expanded', 'true')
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
  // Switching between anchored and touch layouts changes row heights as
  // well as the visible list area. Preserve the keyboard destination.
  new ResizeObserver(() => {
    if (popup.matches(':popover-open') && active?.isConnected)
      active.scrollIntoView({block:'nearest'})
  }).observe(list)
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
  let prefix='',typedAt=0
  popup.onkeydown = e => {
    if (e.isComposing) return
    let next
    if(destination&&e.key.length===1&&e.key!==' '&&!e.ctrlKey&&!e.metaKey&&!e.altKey){
      const key=e.key.toLowerCase()
      prefix=(e.timeStamp-typedAt<650?prefix:'')+key
      typedAt=e.timeStamp
      const rows=Array.from(list.children)
      const start=rows.indexOf(active)
      const find=value=>rows.slice(start+1).concat(rows.slice(0,start+1))
        .find(row=>row.optionLabel.toLowerCase().startsWith(value))
      next=find(prefix)
      if(!next){prefix=key;next=find(key)}
      if(next)highlight(next)
      e.preventDefault()
      e.stopPropagation()
      return
    }
    prefix=''
    switch (e.key) {
      case 'ArrowUp': next = active?.previousElementSibling || list.lastElementChild; break
      case 'ArrowDown': next = active?.nextElementSibling || list.firstElementChild; break
      case 'Home': next = list.firstElementChild; break
      case 'End': next = list.lastElementChild; break
      case ' ': active?.click(); break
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
