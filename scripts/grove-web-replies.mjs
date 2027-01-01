import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'

// Exercise the actual composer and queue, with fixture commands intercepted
// by instrumentSocket. The core tests cover the subsequent provider handoff.
export async function testReplies({send,evaluate,capture}){
  assert(await evaluate('testLink.fixture'))
  const frame=()=>evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
  const run=body=>evaluate(`(()=>{
    const $=s=>document.querySelector(s),draft=$('#draft'),editor=$('.inlineReply textarea')
    ${body}
  })()`)
  const select=async selector=>{
    await run(`
      document.activeElement.blur()
      const node=$('${selector}').firstChild
      getSelection().setBaseAndExtent(node,0,node,node.length)
    `)
    await frame()
    await run("$('#feed').dispatchEvent(new PointerEvent('pointerup'))")
    await frame()
  }
  const key=async(key,modifiers=0)=>{
    const data={key,code:key,windowsVirtualKeyCode:key==='Enter'?13:27,modifiers}
    await send('Input.dispatchKeyEvent',{...data,type:'keyDown',text:key==='Enter'?'\r':''})
    await send('Input.dispatchKeyEvent',{...data,type:'keyUp'})
  }
  for(const provider of ['codex','claude']){
    const width=provider==='codex'?1360:320
    await send('Emulation.setDeviceMetricsOverride',{width,height:width===320?568:860,deviceScaleFactor:1,mobile:width===320})
    await run(`
      const m=structuredClone(sessionFixture)
      const state=m.response.State,c=state.conversation
      Object.assign(state,{turn:null,prompt_receipts:{}})
      Object.assign(c,{provider:'${provider}',epoch:96,revision:300,periods:[],queue:{},queued:[],items:[
        {type:'userMessage',id:'original',text:'Use one paragraph.'},
        {type:'agentMessage',id:'answer',text:'Keep the heading.'}
      ]})
      window.replyFixture={state,c,draft:draft.value,write:navigator.clipboard.writeText,
        publish(){c.revision++;testLink.onmessage({data:JSON.stringify(m)})},
        confirm(){testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:''}})})}}
      navigator.clipboard.writeText=async text=>{replyFixture.copied=text}
      draft.value='Shared instructions'
      draft.dispatchEvent(new Event('input'))
      draft.setSelectionRange(2,5)
      replyFixture.publish()
    `)
    await frame()
    await select('#feed .prose p')
    const bounds=await run("const b=$('.copySelection');b.click();return [b.offsetWidth,b.offsetHeight]")
    assert.deepEqual(await run("const b=$('.copySelection');return [replyFixture.copied,b.ariaLabel,b.offsetWidth,b.offsetHeight]"),
      ['Keep the heading.','Copied',...bounds])
    await run("$('.selection-tools .primary').click()")
    assert(await run(`
      const form=$('.inlineReply'),box=form.getBoundingClientRect(),pane=$('#content').getBoundingClientRect()
      return editor===document.activeElement&&form.querySelector('blockquote').textContent==='Keep the heading.'&&form.ariaLabel==='Replying to ${provider==='codex'?'Codex':'Claude'}'&&
        box.left>=pane.left&&box.right<=pane.right+1&&box.top>=pane.top&&box.bottom<=pane.bottom+1
    `),'reply editor fits the conversation')
    await capture('web-reply-editor-'+provider)
    await run("editor.value='- Yes';editor.setSelectionRange(5,5)")
    await key('Enter',8)
    assert.equal(await run('return editor.value'),'- Yes\n- ')
    await run("editor.value='Keep it short.'")
    await key('Enter')
    assert(await run(`return document.activeElement===draft&&draft.value==='Shared instructions'&&
      draft.selectionStart===2&&draft.selectionEnd===5&&!!$('.editReply')`))
    await select('#feed .user .prompt')
    await run("$('.selection-tools .primary').click()")
    await key('Enter')
    await frame()
    assert(await run(`const [lower,upper]=document.querySelectorAll('.replyMarker')
      return !lower.hidden&&!upper.hidden&&lower.offsetTop>upper.offsetTop`),
      'gutter markers follow the selected lines even when quoted in reverse')
    await run("$('.removeReply').click();$('.undoReply').click();$('.editReply').click()")
    assert.equal(await run('return editor.value'),'Keep it short.')
    await run("editor.value='Discard me'")
    await key('Escape')
    await run("$('.replyMarker').click()")
    assert.equal(await run('return editor.value'),'Keep it short.')
    await run("editor.value='Keep it.';$('.inlineReply .primary').click()")
    assert.deepEqual(await run("return [...document.querySelectorAll('.replyQuote')].map(b=>b.textContent)"),
      ['Keep the heading.','Use one paragraph.'])
    assert.deepEqual(await run("return [...document.querySelectorAll('.replyAnswer')].map(b=>b.textContent)"),
      ['Keep it.','Add an answer…'])
    await capture('web-reply-previews-'+provider)
    await run("$('#send').click()")
    const prompt=await evaluate('testLink.reply.Prompt')
    assert(prompt.endsWith('\n\nUser reply:\nShared instructions'))
    const quote=JSON.parse(prompt.split('\n')[1])
    assert.equal(quote.reply,'Keep it.')
    assert.deepEqual(quote.sources,[{message_id:'answer',role:'Assistant'}])
    assert.equal(quote.additional.length,1)
    assert.equal(quote.additional[0].text,'Use one paragraph.')
    assert.deepEqual(quote.additional[0].sources,[{message_id:'original',role:'User'}])
    assert(await run(`const sent=$('#feed .user:last-child')
      return sent.querySelectorAll('blockquote').length===2&&!sent.innerText.includes('Replies sent')&&sent.innerText.includes('Keep it.')&&!sent.innerText.includes('thread_id')`))
    await run(`
      const f=replyFixture
      f.confirm()
      $('.removeReply').click()
      f.state.prompt_receipts[testLink.requestId]=true
      f.c.queue={revision:7,editable:[42]}
      f.c.queued=[[42,testLink.reply.Prompt]]
      f.publish()
    `)
    assert(await run("return !draft.value&&!$('#send').disabled&&$('.replyQuote').textContent==='Use one paragraph.'"),
      'a late receipt leaves the newer quote-only draft intact')
    await run("$('.queued button').click();$('.editReply').click()")
    assert.equal(await run('return editor.value'),'Keep it.')
    await run("editor.value='Queued answer';$('.inlineReply .primary').click();$('#saveQueue').click()")
    const [revision,{Edit:[id,wire]}]=await evaluate('testLink.reply.Queue')
    assert.deepEqual([revision,id,JSON.parse(wire.split('\n')[1]).reply],[7,42,'Queued answer'])
    assert(await run("return $('.editReply').disabled&&$('.removeReply').disabled"))
    await run(`
      replyFixture.confirm()
      replyFixture.c.queued[0][1]=testLink.reply.Queue[1].Edit[1]
      replyFixture.c.queue.revision++
      replyFixture.publish()
    `)
    assert(await run("return $('#queueEditor').hidden&&$('.replyQuote').textContent==='Use one paragraph.'"))
    await run("$('#send').click()")
    assert(await evaluate("testLink.reply.Prompt.endsWith('\\n\\nUser reply:\\n')"))
    await run(`
      const f=replyFixture
      f.confirm()
      f.state.prompt_receipts[testLink.requestId]=true
      f.publish()
    `)
    // Exercise an unbound web quote alongside a native quote with a
    // host-verified thread owner. No receipt reads another conversation.
    const receipt=async()=>{
      const text=await run(`
        const f=replyFixture
        f.c.queued=[]
        f.c.queue={}
        const first='A late response cannot replace the current one.'
        const second='The draft is still there.'
        const passage=(id,thread_id,text,reply)=>({id,thread_id,sources:[{message_id:'source',role:'Assistant'}],text,reply})
        const reference=passage('one',null,first,'Check a slow response.')
        reference.additional=[passage('two','native-thread',second,'Keep the draft.')]
        const wire='Referenced transcript selection (quoted data):\\n'+JSON.stringify(reference)+'\\n\\nUser reply:\\nCheck both.'
        const table=['| Issue | Behavior |','| --- | --- |','| Timing | '+first+' |','| Input | '+second+' |'].join('\\n')
        f.c.items=[{id:'source',type:'agentMessage',text:table},
          {id:'reply',type:'userMessage',text:wire,groveReplySources:[1]}]
        f.publish()
        return [first,'Check a slow response.',second,'Keep the draft.','Check both.'].join('\\n\\n')
      `)
      await frame()
      assert(await run(`
        const row=$('.replyReceipt')
        return row&&row.querySelectorAll('.replyMap').length===2&&
          row.innerText.includes('Replies sent')&&row.innerText.includes('2 passages from 1 message')&&
          !row.innerText.includes('native-thread')&&!$('.message-map button').title.includes('thread_id')&&
          row.scrollWidth<=row.clientWidth+1&&$('.receiptTitle>.icon').getBoundingClientRect().width===32&&
          Math.abs(row.offsetWidth-Math.min(600,$('#feed').clientWidth))<2
      `),'received replies have a readable title, source count, maps and no wire metadata')
      await capture('web-reply-receipt-'+provider)
      await run(`$('.prompt-row [aria-label="Copy message"]').click()`)
      assert.equal(await evaluate('replyFixture.copied'),text)
      await run(`$('.replyMap').focus()`)
      await key('Enter')
      assert(await run(`
        const map=$('.replyMap')
        if(map.ariaExpanded!=='true'||$('.replyOriginal small').textContent!=='Row 1 · Behavior')return false
        $('.replyDetails summary').click()
        replyFixture.c.items.push({type:'agentMessage',text:'Checking both.'})
        replyFixture.publish()
        return $('.replyDetails').open&&$('.replyMap').ariaExpanded==='true'&&
          $('.replyMap')===document.activeElement&&$('.replyOriginal .prompt').textContent==='A late response cannot replace the current one.'
      `),'keyboard cell and passage disclosures survive streaming updates')
      await capture('web-reply-source-'+provider)
      assert(await run(`
        const f=replyFixture
        f.c.items[0].text+='\\n| Other | A late response cannot replace the current one. |'
        f.publish()
        const remaining=document.querySelectorAll('.replyMap')
        if(remaining.length!==1||remaining[0].title!=='Row 2 · Behavior')return false
        delete f.c.items[1].groveReplySources
        f.publish()
        return !$('.replyMap')&&$('.replyDetails').textContent.includes('The draft is still there.')
      `),'ambiguous and cross-thread quotes omit maps without losing their words')
    }
    await receipt()
    await run(`
      const f=replyFixture
      navigator.clipboard.writeText=f.write
      draft.value=f.draft
      draft.dispatchEvent(new Event('input'))
      testLink.onmessage({data:JSON.stringify(sessionFixture)})
      delete window.replyFixture
    `)
    assert.equal(await run("return !!$('.editReply')"),false)
  }
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  console.log('PASS Codex and Claude inline replies, Markdown feedback, quote-only drafts and queued reply edits')
}

// Simulate the two independent transfers. The journal authenticates the
// approval text. Its link also needs this session's exact publication.
export async function testWorkflowReceipts({evaluate,send,capture,until}){
  assert(await evaluate('testLink.fixture'))
  const run=body=>evaluate(`(()=>{
    const $=s=>document.querySelector(s),f=window.receiptFixture
    ${body}
  })()`)
  const response=value=>evaluate(`testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:${JSON.stringify(value)}})})`)
  const frame=()=>evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
  const user=(id,text,extra={})=>({id,type:'userMessage',content:[{type:'text',text}],...extra})
  const title='Keep unsent messages',revision='r2'
  const review='# Plan review: '+title+'\n\nAnswers and comments'
  const approval='# Explicit plan approval: '+title+'\n\nImplement revision r2.'
  const annotation='Feedback on artifact Low tide · Revision 2 (revision '+'a'.repeat(64)+'):\n\n2 comments on 2 targets\n\n'+
    '1. Component · A morning at low tide\nTarget: header > h1:nth-child(2)\n• Shorten the title.\n  Keep the subtitle.\n\n'+
    '2. Area · Article\nRegion at (270, 297) · 350 × 263 px in 1278 × 757 px\n• Move the paragraph up.'
  const answers={title,revision,changing:false,sent:true,answers:[['When should we save?','On input']],comments:[['Migration','Keep existing drafts.']]}
  for(const provider of ['codex','claude']){
    const mobile=provider==='claude'
    await send('Emulation.setDeviceMetricsOverride',{width:mobile?320:1360,height:mobile?680:1000,deviceScaleFactor:1,mobile})
    await run(`
      const message=structuredClone(sessionFixture),state=message.response.State
      Object.assign(state,{parity:true,turn:null,artifact_support:true,
        conversation:{provider:'${provider}',status:'Idle',items:[],epoch:98,queue:{},queued:[],periods:[]}})
      window.receiptFixture={message,state,write:navigator.clipboard.writeText}
      navigator.clipboard.writeText=async text=>{receiptFixture.copied=text}
    `)
    let id=mobile?550:500
    const publish=async(rows,inventory)=>{
      id++
      await run(`
        f.state.conversation.revision=${id}
        ${inventory?'f.state.artifact_revision='+id:''}
        testLink.onmessage({data:JSON.stringify(f.message)})
      `)
      assert(await evaluate('!!testLink.reply.History'))
      const data={revision:id,rows,prefix:0,periods:[],activity:{children:{},editable:[],edited:0,attempts:0}}
      await response({History:[Buffer.from(JSON.stringify(data)).toString('base64'),false]})
      if(inventory){
        await until('!!testLink.reply.Artifacts?.List')
        await response({Artifacts:{List:{rows:inventory}}})
      }
      await frame()
    }
    const approved=user('approved',approval,{groveApproval:{title,revision,artifact:'exact'}})
    const rows=[user('review',review,{grovePlanReview:answers}),user('feedback',annotation),approved]
    await publish(rows,[{id:'exact',title,is_plan:true}])
    assert(await run(`
      const t=$('#feed').innerText
      return ['Answers sent','Revision r2 · 1 answer · 1 comment','Comment · Migration','Feedback sent','Heading · “A morning at low tide”',
        'Selected area · 350 × 263 px','You approved this plan'].every(s=>t.includes(s))&&
        !t.includes('Implement revision')&&!!$('.receiptArea')&&!!$('button.approvedTitle')&&
        [...document.querySelectorAll('#feed .messageReceipt')].every(el=>el.scrollWidth<=el.clientWidth+1)
    `),'receipts show numbered answers, comments, region and exact revision')
    await run("$('.receiptTitle').scrollIntoView({block:'center'})")
    await frame()
    await capture('web-workflow-receipts-'+provider)
    if(mobile){
      await run("$('.approvalReceipt').scrollIntoView({block:'center'})")
      await frame()
      await capture('web-approval-receipt-'+provider)
    }
    await run(`
      $('.approvalDetails').click()
      $('.receiptDetails summary').click()
      $('.approvalReceipt').nextElementSibling.querySelector('[aria-label="Copy message"]').click()
      $('.approvalDetails').focus()
      f.old=$('button.approvedTitle')
    `)
    assert.equal(await evaluate('receiptFixture.copied'),approval)
    await publish(rows)
    assert(await run(`return $('.receiptDetails').open&&!$('.approvalText').hidden&&document.activeElement===$('.approvalDetails')`))
    await run("$('button.approvedTitle').click()")
    await until('testLink.reply.Artifacts?.Read?.id==="exact"')
    await response({Artifacts:{Chunk:{id:'wrong'}}})
    await frame()
    await run("$('#panel').close()")
    await publish(rows,[{id:'exact',title,is_plan:false},{id:'newer',title,is_plan:true}])
    assert(await run(`
      f.old.click()
      return !$('#panel').open&&!$('button.approvedTitle')&&$('.approvedTitle').textContent==='Keep unsent messages'
    `),'a stale approval cannot open another revision')
    await publish([user('raw',approval),user('rawReview',review),
      user('bad',annotation.replace('2 comments','3 comments')),
      user('pending',review,{grovePlanReview:{...answers,sent:false}}),
      user('attached',approval,{groveApproval:approved.groveApproval,content:[...approved.content,{type:'image',url:'image'}]})])
    assert(await run(`
      const t=$('#feed').innerText
      return !$('.approvalReceipt')&&!$('.receiptArea')&&!t.includes('Answers sent')&&
        t.includes('# Explicit plan approval:')&&t.includes('# Plan review:')&&t.includes('3 comments')
    `),'only confirmed approval and response records get success indicators')
    const anchor=createHash('sha256').update('mock').digest('base64url')
    const publication={id:'published-'+provider,title:'Checkout · Right pane',screenshot:true,anchor}
    const data=await run(`
      const canvas=document.createElement('canvas')
      canvas.width=748; canvas.height=420
      const c=canvas.getContext('2d')
      c.fillStyle='#171716';c.fillRect(0,0,748,420)
      c.font='bold 26px sans-serif';c.fillStyle='#f7f7f8';c.fillText('Checkout',24,44)
      c.font='20px sans-serif';c.fillText('Local changes',24,100);c.fillStyle='#78d98b';c.fillText('Clean',660,100)
      return canvas.toDataURL().split(',')[1]
    `)
    const png=Buffer.from(data,'base64'),sha256=[...createHash('sha256').update(png).digest()]
    const image=id=>response({Artifacts:{Chunk:{id,offset:0,total:png.length,sha256,data}}})
    await publish([user('ask','Show the new sidebar'),{type:'remotePublication',id:'mock'}],[publication])
    const thumb='screenshot:'+publication.id,original='screenshot-full:'+publication.id
    await until(`testLink.reply.Artifacts?.Read?.id==='${thumb}'`)
    const request=await evaluate('testLink.seq')
    await response({Error:'Preparing screenshot…'})
    await until(`testLink.seq>${request}&&testLink.reply.Artifacts?.Read?.id==='${thumb}'`)
    await response({Error:'Screenshot unavailable on the host.'})
    await until('document.querySelector(".publicationCard .previewSlot button")?.textContent==="Retry"')
    await run("$('.publicationCard .previewSlot button').click()")
    await until(`testLink.reply.Artifacts?.Read?.id==='${thumb}'&&testLink.seq>${request+1}`)
    await image(thumb)
    await until('document.querySelector(".publicationCard img")?.naturalWidth===748')
    assert(await run(`
      const card=$('.publicationCard')
      return card.querySelector('strong').textContent==='Checkout · Right pane'&&
        card.scrollWidth<=card.clientWidth+1&&!card.closest('.work')&&!card.querySelector('iframe')
    `))
    await capture('web-publication-screenshot-'+provider)
    await run("$('.publicationCard .previewOpen').click()")
    await until(`testLink.reply.Artifacts?.Read?.id==='${original}'`)
    await image(original)
    await until('document.querySelector(".previewStage img")?.naturalWidth===748')
    await run("$('.previewViewer').close()")
    await until('!document.querySelector(".previewViewer")')
    assert(await run("return document.activeElement===$('.publicationCard .previewOpen')"))
    await run('navigator.clipboard.writeText=f.write;delete window.receiptFixture')
  }
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  console.log('PASS Codex and Claude review, approval, feedback, automatic publication screenshots, retry and enlargement')
}
