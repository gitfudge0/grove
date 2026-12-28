// Included after evaluate()/pump() in the standalone native harness. Invoke
// grove_html_keyboard_probes(doc, window, results) once the page is loaded.
@interface GroveHTMLEditProbe : NSView
@property(nonatomic, copy) NSString *lastAction;
@property(nonatomic, copy) NSString *lastKey;
@end
@implementation GroveHTMLEditProbe
- (BOOL)acceptsFirstResponder { return YES; }
- (void)keyDown:(NSEvent *)event { self.lastKey = event.characters; }
- (void)selectAll:(id)sender { self.lastAction = @"selectAll:"; }
- (void)copy:(id)sender { self.lastAction = @"copy:"; }
- (void)paste:(id)sender { self.lastAction = @"paste:"; }
- (void)cut:(id)sender { self.lastAction = @"cut:"; }
- (void)undo:(id)sender { self.lastAction = @"undo:"; }
- (void)redo:(id)sender { self.lastAction = @"redo:"; }
@end
static NSEvent *grove_html_edit_test_event(NSWindow *window, NSString *key, NSEventModifierFlags modifiers) {
    return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:modifiers timestamp:0 windowNumber:window.windowNumber
        context:nil characters:key charactersIgnoringModifiers:key isARepeat:NO keyCode:0];
}
// Exercise the real shadow textarea while the document tries to consume
// shortcuts. The caller saves and restores the pasteboard around this probe.
static void grove_html_comment_probes(GroveHTMLDocument *doc, NSWindow *window, NSMutableDictionary *results) {
    evaluate(doc.web, @"window.startCommentTest()");
    pump(0.1);
    BOOL arrows = YES;
    for (NSUInteger i = 0; i < 2; i++) {
        NSString *key = i ? @"\uF703" : @"\uF702";
        [window sendEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
            modifierFlags:NSEventModifierFlagNumericPad | NSEventModifierFlagFunction
            timestamp:0 windowNumber:window.windowNumber context:nil characters:key
            charactersIgnoringModifiers:key isARepeat:NO keyCode:i ? 124 : 123]];
        pump(0.1);
        arrows &= [evaluate(doc.web, @"comment.selectionStart") isEqual:@(i + 1)];
        arrows &= [evaluate(doc.web, @"comment.value === 'ABCD' && comment.selectionStart === comment.selectionEnd") isEqual:@YES];
    }
    results[@"comment_arrows"] = @(arrows);
    evaluate(doc.web, @"comment.setSelectionRange(1,3)");
    BOOL copied = grove_html_route_edit_event(grove_html_edit_test_event(window, @"c", NSEventModifierFlagCommand));
    pump(0.1);
    copied &= [[NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString] isEqual:@"BC"];
    evaluate(doc.web, @"comment.setSelectionRange(4,4)");
    BOOL pasted = grove_html_route_edit_event(grove_html_edit_test_event(window, @"v", NSEventModifierFlagCommand));
    pump(0.1);
    results[@"comment_clipboard"] = @((BOOL)(copied && pasted && [evaluate(doc.web, @"comment.value") isEqual:@"ABCDBC"]));
    results[@"comment_function_keys"] = evaluate(doc.web,
        @"(()=>{const allowed=(data,inputType='insertText',isComposing=false)=>comment.dispatchEvent("
         "new InputEvent('beforeinput',{data,inputType,isComposing,cancelable:true,composed:true,bubbles:true}));"
         "return [0xf700,0xf701,0xf702,0xf703].every(code=>!allowed(String.fromCharCode(code)))"
         "&& allowed('a') && allowed('\\uf702','insertFromPaste') && allowed('\\uf702','insertText',true)})()");
    // The offscreen window is never key. Model :focus-visible with an
    // equally specific class so the focused cascade is exercised here too.
    results[@"comment_save_stable"] = evaluate(doc.web,
        @"(()=>{const save=testRoot.querySelector('[data-do=save]');"
        "const bounds=()=>[comment.getBoundingClientRect().height,save.getBoundingClientRect().top];"
        "const style=testRoot.querySelector('style'),css=style.textContent;"
        "style.textContent=css.replaceAll(':focus-visible','.probeFocus');"
        "comment.classList.add('probeFocus');const focused=bounds();"
        "comment.classList.remove('probeFocus');comment.blur();const blurred=bounds();"
        "style.textContent=css;comment.focus();"
        "return focused[0]>0 && focused.every((v,i)=>v===blurred[i])})()");
    results[@"comment_save"] = evaluate(doc.web,
        @"comment.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',metaKey:true,bubbles:true,composed:true,cancelable:true}));"
        "window.savedComments=JSON.parse(__groveTakeResponse());"
        "savedComments.answers.list==='1' && JSON.parse(savedComments.answers.draft).threads[0].notes[0].text==='ABCDBC'");
    // Reports may acquire Grove colors after mount, override them on the
    // body, or switch the shared document theme without a reload.
    evaluate(doc.web, @"window.themeStyle=document.createElement('style');document.head.append(themeStyle);"
        "window.matchesMode=dark=>testRoot.querySelector('#annotations').classList.contains('dark')===dark"
        " && JSON.parse(__groveTakeResponse()).answers.dark===(dark?'1':'0');"
        "themeStyle.textContent='html{background:#111}'");
    results[@"theme_injected"] = evaluate(doc.web, @"matchesMode(true)");
    evaluate(doc.web, @"document.body.style.background='white'");
    results[@"theme_body"] = evaluate(doc.web, @"matchesMode(false)");
    evaluate(doc.web, @"document.documentElement.dataset.theme='dark'");
    results[@"theme_manual"] = evaluate(doc.web, @"matchesMode(true)");
    evaluate(doc.web, @"document.documentElement.dataset.theme='light'");
    results[@"theme_light"] = evaluate(doc.web, @"matchesMode(false)");
    evaluate(doc.web, @"themeStyle.remove();document.body.style.background='';"
        "delete document.documentElement.dataset.theme;finishCommentTest()");
}
static void grove_html_keyboard_probes(GroveHTMLDocument *doc, NSWindow *window, NSMutableDictionary *results) {
    NSView *originalParent = doc.clip.superview;
    GroveHTMLEditProbe *host = [[GroveHTMLEditProbe alloc] initWithFrame:originalParent.bounds];
    [originalParent addSubview:host];
    grove_html_show((__bridge void *)doc, (__bridge void *)host, 0, 0, 640, 480, 0, 0, 640, 480);
    [window makeFirstResponder:doc.web];
    BOOL nativeOwnedFocus = [(NSView *)window.firstResponder isDescendantOf:doc.clip];
    grove_html_focus_host((__bridge void *)host);
    [window sendEvent:grove_html_edit_test_event(window, @" ", 0)];
    results[@"composer_reclaims_native_space"] = @((BOOL)(nativeOwnedFocus &&
        window.firstResponder == host && [host.lastKey isEqualToString:@" "]));
    GroveHTMLEditProbe *other = [GroveHTMLEditProbe new];
    [originalParent addSubview:other];
    [window makeFirstResponder:other];
    grove_html_focus_host((__bridge void *)host);
    results[@"composer_preserves_other_native_focus"] = @((BOOL)(window.firstResponder == other));
    [other removeFromSuperview];
    grove_html_show((__bridge void *)doc, (__bridge void *)originalParent, 0, 0, 640, 480, 0, 0, 640, 480);
    [host removeFromSuperview];
    GroveHTMLEditProbe *probe = [GroveHTMLEditProbe new];
    [doc.clip addSubview:probe];
    [window makeFirstResponder:probe];
    BOOL dispatch = YES;
    NSArray *keys = @[@"a", @"c", @"v", @"x", @"z", @"z"];
    NSArray *actions = @[@"selectAll:", @"copy:", @"paste:", @"cut:", @"undo:", @"redo:"];
    for (NSUInteger i = 0; i < keys.count; i++) {
        probe.lastAction = nil;
        NSEventModifierFlags flags = NSEventModifierFlagCommand | (i == 5 ? NSEventModifierFlagShift : 0);
        dispatch &= grove_html_route_edit_event(grove_html_edit_test_event(window, keys[i], flags));
        dispatch &= [probe.lastAction isEqualToString:actions[i]];
    }
    results[@"editing_dispatch"] = @(dispatch);
    BOOL ignored = !grove_html_route_edit_event(grove_html_edit_test_event(window, @"a", 0));
    ignored &= !grove_html_route_edit_event(grove_html_edit_test_event(window, @"a", NSEventModifierFlagCommand | NSEventModifierFlagOption));
    ignored &= !grove_html_route_edit_event(grove_html_edit_test_event(window, @"p", NSEventModifierFlagCommand));
    doc.clip.hidden = YES;
    ignored &= !grove_html_route_edit_event(grove_html_edit_test_event(window, @"a", NSEventModifierFlagCommand));
    doc.clip.hidden = NO;
    [window.contentView addSubview:probe];
    ignored &= !grove_html_route_edit_event(grove_html_edit_test_event(window, @"a", NSEventModifierFlagCommand));
    results[@"editing_host_and_hidden_untouched"] = @(ignored);
    [probe removeFromSuperview];
    [window makeFirstResponder:doc.web];
    evaluate(doc.web, @"document.querySelector('#name').focus();document.querySelector('#name').value='Native selection';document.querySelector('#name').setSelectionRange(2,2)");
    pump(0.1);
    BOOL routed = grove_html_route_edit_event(grove_html_edit_test_event(window, @"a", NSEventModifierFlagCommand));
    pump(0.1);
    id selection = evaluate(doc.web, @"(()=>{let e=document.querySelector('#name');return e.selectionStart===0&&e.selectionEnd===e.value.length})()");
    results[@"editing_webkit_select_all"] = @((BOOL)(routed && [selection isEqual:@YES]));
    // Preserve every available pasteboard representation; do not log clipboard
    // contents. These are real WebKit editing actions, not script replacements.
    NSUndoManager *hostUndo = window.undoManager;
    BOOL hostCouldUndo = hostUndo.canUndo, hostCouldRedo = hostUndo.canRedo;
    NSPasteboard *pasteboard = NSPasteboard.generalPasteboard;
    NSMutableArray<NSPasteboardItem *> *savedItems = [NSMutableArray new];
    for (NSPasteboardItem *item in pasteboard.pasteboardItems) {
        NSPasteboardItem *saved = [NSPasteboardItem new];
        for (NSPasteboardType type in item.types) {
            NSData *data = [item dataForType:type];
            if (data) [saved setData:data forType:type];
        }
        [savedItems addObject:saved];
    }
    @try {
        BOOL copied = grove_html_route_edit_event(grove_html_edit_test_event(window, @"c", NSEventModifierFlagCommand));
        pump(0.1);
        copied &= [[pasteboard stringForType:NSPasteboardTypeString] isEqualToString:@"Native selection"];
        BOOL cut = grove_html_route_edit_event(grove_html_edit_test_event(window, @"x", NSEventModifierFlagCommand));
        pump(0.1);
        cut &= [evaluate(doc.web, @"document.querySelector('#name').value") isEqual:@""];
        BOOL undone = grove_html_route_edit_event(grove_html_edit_test_event(window, @"z", NSEventModifierFlagCommand));
        pump(0.1);
        undone &= [evaluate(doc.web, @"document.querySelector('#name').value") isEqual:@"Native selection"];
        BOOL redone = grove_html_route_edit_event(grove_html_edit_test_event(window, @"z", NSEventModifierFlagCommand | NSEventModifierFlagShift));
        pump(0.1);
        redone &= [evaluate(doc.web, @"document.querySelector('#name').value") isEqual:@""];
        [pasteboard clearContents];
        [pasteboard setString:@"Native pasted text" forType:NSPasteboardTypeString];
        BOOL pasted = grove_html_route_edit_event(grove_html_edit_test_event(window, @"v", NSEventModifierFlagCommand));
        pump(0.1);
        pasted &= [evaluate(doc.web, @"document.querySelector('#name').value") isEqual:@"Native pasted text"];
        results[@"editing_webkit_copy_cut_paste"] = @((BOOL)(copied && cut && pasted));
        results[@"editing_webkit_undo_redo"] = @((BOOL)(undone && redone));
        results[@"editing_undo_stack_owned"] = @((BOOL)(doc.web.undoManager == doc.clip.undoManager && doc.web.undoManager != hostUndo && hostUndo.canUndo == hostCouldUndo && hostUndo.canRedo == hostCouldRedo));
        results[@"editing_webkit_detail"] = @{ @"copied": @(copied), @"cut": @(cut), @"pasted": @(pasted), @"undone": @(undone), @"redone": @(redone) };
        grove_html_comment_probes(doc, window, results);
    } @finally {
        [pasteboard clearContents];
        if (savedItems.count) [pasteboard writeObjects:savedItems];
    }
}
