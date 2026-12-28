// Exercise the private sidebar in a separate native view, clipped alongside
// the publication. A programmatic click must not produce a submission.
static void probe_sidebar(NSWindow *window, NSString *path, NSMutableDictionary *results) {
    NSData *source = [NSData dataWithContentsOfFile:path];
    void *handle = grove_html_create(source.bytes, source.length);
    if (!handle) return;
    GroveHTMLDocument *doc = (__bridge GroveHTMLDocument *)handle;
    grove_html_show(handle, (__bridge void *)window.contentView, 0, 0, 640, 480, 356, 0, 284, 480);
    for (int i = 0; i < 500 && !doc.status; i++) pump(0.01);
    results[@"sidebar_colors"] = evaluate(doc.web,
        @"window.sideBG=()=>getComputedStyle(testRoot.querySelector('#side')).backgroundColor;"
        "__groveList('',{version:'0',dark:'1'});window.darkBG=sideBG();"
        "__groveList('',{version:'1',dark:'0'});darkBG==='rgb(17, 17, 17)' && sideBG()==='rgb(255, 255, 255)'");
    evaluate(doc.web, @"window.field=testRoot.querySelector('#overall');"
        "field.value='Please clarify';field.dispatchEvent(new Event('input',{bubbles:true}))");
    pump(0.1);
    void (^click)(NSString *) = ^(NSString *action) {
        NSString *script = [NSString stringWithFormat:
            @"(()=>{const r=testRoot.querySelector('[data-do=%@]').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()", action];
        id point = evaluate(doc.web, script);
        if (![point isKindOfClass:NSArray.class]) return;
        NSPoint p = [doc.web convertPoint:NSMakePoint([point[0] doubleValue], [point[1] doubleValue]) toView:nil];
        for (int i = 0; i < 2; ++i) {
            NSEvent *event = [NSEvent mouseEventWithType:i ? NSEventTypeLeftMouseUp : NSEventTypeLeftMouseDown
                location:p modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
                context:nil eventNumber:1 clickCount:1 pressure:1.0];
            if (i) [doc.web mouseUp:event]; else [doc.web mouseDown:event];
            pump(0.08);
        }
    };
    click(@"addOverall");
    results[@"overall_added"] = evaluate(doc.web,
        @"JSON.parse(__groveTakeResponse()).action==='draft' && JSON.parse(__groveTakeResponse()).action==='addOverall'");
    evaluate(doc.web, @"__groveList(JSON.stringify({threads:[{no:1,anchor:{kind:'whole',name:'Whole artifact'},"
        "notes:[{id:1,text:'Please clarify'}]}],incomplete:[]}),{version:'2',added:'1',selected:'1'});"
        "testRoot.querySelector('[data-do=send]').click()");
    results[@"script_send_blocked"] = evaluate(doc.web, @"__groveTakeResponse()===null");
    click(@"send");
    click(@"send");
    results[@"sidebar_once"] = evaluate(doc.web,
        @"window.batch=JSON.parse(__groveTakeResponse());batch.action==='send' && batch.answers.version==='2' && "
        "JSON.parse(batch.response)[0].notes[0]==='Please clarify' && __groveTakeResponse()===null");
    evaluate(doc.web, @"__groveResult('failed','Busy')");
    click(@"send");
    results[@"sidebar_retry"] = evaluate(doc.web,
        @"JSON.parse(__groveTakeResponse()).response===batch.response");
    evaluate(doc.web, @"__groveResult('sent','')");
    pump(1.2);
    click(@"history");
    results[@"sidebar_history"] = evaluate(doc.web,
        @"testRoot.querySelector('.history .text')?.textContent==='Please clarify' && "
        "!testRoot.querySelector('.history .note button') && testRoot.querySelector('[data-do=send]').disabled");
    grove_html_destroy(handle);
}
