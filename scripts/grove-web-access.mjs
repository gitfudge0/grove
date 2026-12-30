// Real one-time links on the disposable local host or the pinned HTTPS fixture.
// Run before installing the browser interaction fixtures.
import assert from 'node:assert/strict'

export async function testWebAccess({network, cli, evaluate, send, until, wait}) {
  const status = () => JSON.parse(cli('web-status'))
  const host = status()
  assert.equal(host.local, !network)
  assert.equal(host.network, network)
  assert.equal(host.origin, cli('web-url'))

  // Always change documents. A fragment-only navigation skips app startup.
  async function open(url) {
    await send('Page.navigate', {url:'about:blank'})
    await until('location.href === "about:blank"')
    if (!url) return
    assert.equal(new URL(url).origin, host.origin)
    assert(url.startsWith(host.origin + (network ? '/#pair=' : '/#open=')))
    await send('Page.navigate', {url})
    await until('document.getElementById("pair") && !location.hash')
  }

  async function replay(url) {
    await open(url)
    await until('document.getElementById("pairState").textContent.match(/no longer valid|Access denied/) !== null')
    assert.equal(status().pending, null)
    assert.deepEqual(status().sessions, [])
  }

  async function checkSession(access) {
    await until('document.getElementById("network").textContent === "Connected"')
    const {sessions, pending} = status()
    assert.equal(pending, null)
    assert.equal(sessions.length, 1)
    const [session] = sessions
    assert.equal(session.access, access)
    assert.equal(session.workspace, host.active_workspace)
    assert.match(session.name, /^Chrome\b/)
    assert(session.seconds_left > 0 && session.seconds_left <= 28800)
    assert.equal(await evaluate('document.getElementById("composer").hidden'), access === 'View')
    assert.equal(await evaluate('document.getElementById("dictate").disabled'), access === 'View')
    assert.equal(await evaluate('document.getElementById("speechSettings").hidden'),access==='View')
    assert.equal(await evaluate("fetch('/speech/catalog',{method:'POST'}).then(r=>r.status)"),access==='View'?403:200)
    assert.equal(await evaluate("fetch('/speech/file/en-ru-uk.tzf.gz',{method:'POST'}).then(r=>r.status)"),403)
    if(access==='View'){
      assert.equal(await evaluate("fetch('/speech/check',{method:'POST'}).then(r=>r.status)"),403)
      assert.equal(await evaluate("fetch('/speech/file/en-ru-uk.tzf.gz',{method:'POST',headers:{'X-Grove-Download':'0'.repeat(40)}}).then(r=>r.status)"),403)
    }
    assert.equal(await evaluate('!document.getElementById("launchTerminal").hidden'), access === 'Development')
    return session.id
  }

  async function revoke(id) {
    cli('web-revoke', id)
    await until('!document.getElementById("pair").hidden')
    assert(await evaluate('document.getElementById("pairState").textContent.includes("revoked")'))
    assert.deepEqual(status().sessions, [])
  }

  if (network) {
    for (const [level, access] of [['deny'], ['view','View'], ['agents','Agents'], ['full','Development']]) {
      const {url, id} = JSON.parse(cli('web-invite-details'))
      assert.equal(status().invite_id, id)
      await open(url)
      await wait(() => status().pending)
      const request = status()
      assert.equal(request.invite_id, null)
      assert.equal(request.workspace, host.active_workspace)
      assert.match(request.pending_name, /^Chrome\b/)
      await until('document.getElementById("pairState").textContent.includes('+JSON.stringify(request.pending)+')')
      assert(await evaluate('document.getElementById("workspace").hidden'))
      assert.deepEqual(request.sessions, [])
      if (level === 'deny') {
        cli('web-deny', request.pending)
        await until('document.getElementById("pairState").textContent.includes("declined")')
        assert(await evaluate('!document.getElementById("code").hidden'))
      } else {
        const peer = cli('web-approve', request.pending, level)
        assert.equal(await checkSession(access), peer)
        if (level === 'view') {
          const next = cli('web-invite')
          await open(next)
          await wait(() => status().pending)
          assert.deepEqual(status().sessions, [])
          cli('web-deny', status().pending)
          await until('document.getElementById("pairState").textContent.includes("declined")')
          await replay(next)
        } else {
          await revoke(peer)
        }
      }
      await replay(url)
    }
    console.log('PASS HTTPS QR links, matching numbers, denial, all grants, revocation and replay rejection')
  } else {
    await open(cli('web-open'))
    const peer = await checkSession('Development')
    const url = cli('web-open')
    await open(url)
    assert.equal(await checkSession('Development'), peer)
    await revoke(peer)
    await replay(url)
    console.log('PASS one-click local login, session reuse, revocation and replay rejection')
    for(const [level,access] of [['view','View'],['agents','Agents']]){
      await open()
      await send('Page.navigate',{url:host.origin})
      await until('document.getElementById("code") && document.readyState==="complete"')
      await evaluate('document.getElementById("code").value='+JSON.stringify(cli('web-code'))+';document.getElementById("pairForm").requestSubmit()')
      await wait(()=>status().pending)
      const pending=status().pending
      await until('document.getElementById("pairState").textContent.includes('+JSON.stringify(pending)+')')
      const id=cli('web-approve',pending,level)
      assert.equal(await checkSession(access),id)
      assert(await evaluate('document.getElementById("checkoutPanel").hidden && document.getElementById("toggleCheckout").hidden'))
      assert.equal(await evaluate('document.getElementById("historyButton").hidden'),access==='View')
      assert.equal(await evaluate('document.getElementById("home").hidden'),access==='View')
      assert(await evaluate('!document.querySelector("#project option[value=add-project]")'))
      await revoke(id)
    }
    console.log('PASS local View and Agents grants restrict Home, session history, terminal and checkout controls')
  }
  await open()
}
