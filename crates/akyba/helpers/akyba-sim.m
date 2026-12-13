// akyba-sim: Akyba's hands on an iOS simulator. One process per simulator, started by Akyba as
// "akyba-sim <udid> <width> <height>" (the screen in points). It reads one JSON command a line on
// stdin and answers each with one JSON line on stdout: {"ok":true}, or {"ok":false,"error":"..."}
// in words a person can read. The first line it writes says whether it found the simulator.
//
// It needs nothing installed beyond Xcode: it loads Xcode's own simulator frameworks
// (CoreSimulator, SimulatorKit) and macOS's accessibility translation at run time, and reaches
// the simulator the way Simulator.app does, through its HID ports and its accessibility server.
// These are private interfaces, so every symbol is looked up and checked: when a new Xcode moves
// one, the command that needs it answers why, and the others keep working.
//
// Commands, in the simulator's points:
//   {"do":"touch","x":1,"y":2,"phase":"down"|"up"}   a finger going down or coming up
//   {"do":"tap","x":1,"y":2}
//   {"do":"swipe","x":1,"y":2,"x2":3,"y2":4,"duration":0.3}
//   {"do":"button","button":"home"|"lock"|"side-button"|"siri"}
//   {"do":"type","text":"..."}   US keyboard keys; "untypeable" when a character has none
//   {"do":"paste"}               Command-V, for text put on the simulator's pasteboard first
//   {"do":"describe"}            the accessibility tree of the app in front: {"ok":true,"tree":{...}}

#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#import <dlfcn.h>
#import <objc/message.h>

typedef void *(*MouseMessage)(CGPoint *, CGPoint *, uint32_t, int32_t, CGSize, uint32_t);
typedef void *(*ButtonMessage)(int32_t, int32_t, int32_t);
typedef void *(*KeyMessage)(uint32_t, uint32_t);

// Where a touch goes (the screen's digitizer) and where a hardware button does.
static const uint32_t kTouchTarget = 0x32;
static const int32_t kButtonTarget = 0x33;
// Down and up, for touches (as mouse events), buttons and keys.
static const int32_t kDown = 1, kUp = 2;
static const uint32_t kLeftShift = 225, kLeftCommand = 227, kV = 25;

static id gDevice;
static id gClient;
static double gWidth, gHeight;
static dispatch_queue_t gQueue;

static void Answer(NSDictionary *answer) {
    NSData *json = [NSJSONSerialization dataWithJSONObject:answer options:0 error:nil];
    fwrite(json.bytes, 1, json.length, stdout);
    fputc('\n', stdout);
    fflush(stdout);
}

static NSDictionary *Failure(NSString *why) { return @{@"ok": @NO, @"error": why}; }

static NSString *DeveloperDir(void) {
    NSTask *task = [NSTask new];
    task.executableURL = [NSURL fileURLWithPath:@"/usr/bin/xcode-select"];
    task.arguments = @[@"-p"];
    NSPipe *pipe = [NSPipe pipe];
    task.standardOutput = pipe;
    task.standardError = [NSFileHandle fileHandleWithNullDevice];
    if (![task launchAndReturnError:nil]) return @"/Applications/Xcode.app/Contents/Developer";
    NSData *data = [pipe.fileHandleForReading readDataToEndOfFile];
    [task waitUntilExit];
    NSString *path = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    return [path stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
}

// The simulator, found by its UDID in the default device set, or nil.
static id FindDevice(NSString *udid) {
    NSString *developer = DeveloperDir();
    // SimulatorKit moved into Xcode's SharedFrameworks in Xcode 27; older ones keep it beside the
    // developer tools. Both are tried.
    NSArray *frameworks = @[
        @"/Library/Developer/PrivateFrameworks/CoreSimulator.framework/CoreSimulator",
        [developer stringByAppendingString:@"/Library/PrivateFrameworks/CoreSimulator.framework/CoreSimulator"],
        [developer stringByAppendingString:@"/../SharedFrameworks/SimulatorKit.framework/SimulatorKit"],
        [developer stringByAppendingString:@"/Library/PrivateFrameworks/SimulatorKit.framework/SimulatorKit"],
    ];
    for (NSString *path in frameworks) dlopen(path.fileSystemRepresentation, RTLD_NOW);
    Class contextClass = NSClassFromString(@"SimServiceContext");
    SEL shared = NSSelectorFromString(@"sharedServiceContextForDeveloperDir:error:");
    if (![contextClass respondsToSelector:shared]) return nil;
    NSError *error = nil;
    id context = ((id (*)(id, SEL, id, NSError **))objc_msgSend)(contextClass, shared, developer, &error);
    SEL deviceSet = NSSelectorFromString(@"defaultDeviceSetWithError:");
    if (![context respondsToSelector:deviceSet]) return nil;
    id set = ((id (*)(id, SEL, NSError **))objc_msgSend)(context, deviceSet, &error);
    for (id device in [set valueForKey:@"devices"]) {
        if ([[[device valueForKey:@"UDID"] UUIDString] isEqualToString:udid]) return device;
    }
    return nil;
}

// CoreSimulator's state for a booted device.
static BOOL Booted(void) { return [[gDevice valueForKey:@"state"] integerValue] == 3; }

static void *Function(const char *name) { return dlsym(RTLD_DEFAULT, name); }

// The HID client, made on first use and again after it fails (the simulator rebooted).
static id Client(NSString **why) {
    if (gClient) return gClient;
    Class clientClass = NSClassFromString(@"_TtC12SimulatorKit24SimDeviceLegacyHIDClient");
    if (!clientClass) {
        *why = @"This Xcode's simulator has no input Akyba can reach.";
        return nil;
    }
    NSError *error = nil;
    gClient = ((id (*)(id, SEL, id, NSError **))objc_msgSend)([clientClass alloc],
        NSSelectorFromString(@"initWithDevice:error:"), gDevice, &error);
    if (!gClient) *why = @"The simulator didn't let Akyba in.";
    return gClient;
}

// Sends one HID message (which the client frees), waiting until the simulator took it.
static BOOL Send(void *message, NSString **why) {
    if (!message) {
        *why = @"The simulator's input didn't take that.";
        return NO;
    }
    id client = Client(why);
    if (!client) {
        free(message);
        return NO;
    }
    dispatch_semaphore_t sent = dispatch_semaphore_create(0);
    __block NSError *failure = nil;
    void (^completion)(NSError *) = ^(NSError *error) {
        failure = error;
        dispatch_semaphore_signal(sent);
    };
    ((void (*)(id, SEL, void *, BOOL, dispatch_queue_t, id))objc_msgSend)(client,
        NSSelectorFromString(@"sendWithMessage:freeWhenDone:completionQueue:completion:"), message, YES, gQueue,
        completion);
    if (dispatch_semaphore_wait(sent, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) != 0 || failure) {
        gClient = nil;
        *why = @"The simulator's input stopped answering.";
        return NO;
    }
    return YES;
}

static BOOL OnScreen(double x, double y) {
    return isfinite(x) && isfinite(y) && x >= 0 && y >= 0 && x <= gWidth && y <= gHeight;
}

static BOOL Touch(double x, double y, int32_t phase, NSString **why) {
    MouseMessage message = (MouseMessage)Function("IndigoHIDMessageForMouseNSEvent");
    if (!message) {
        *why = @"This Xcode's simulator takes no touches Akyba can send.";
        return NO;
    }
    // The point as a fraction of the screen, as Simulator.app sends it (a unit size).
    CGPoint point = CGPointMake(x / gWidth, y / gHeight);
    return Send(message(&point, NULL, kTouchTarget, phase, CGSizeMake(1, 1), 0), why);
}

static BOOL Key(uint32_t usage, int32_t direction, NSString **why) {
    KeyMessage message = (KeyMessage)Function("IndigoHIDMessageForKeyboardArbitrary");
    if (!message) {
        *why = @"This Xcode's simulator takes no typing Akyba can send.";
        return NO;
    }
    return Send(message(usage, (uint32_t)direction), why);
}

static BOOL Press(uint32_t usage, BOOL shift, NSString **why) {
    if (shift && !Key(kLeftShift, kDown, why)) return NO;
    BOOL pressed = Key(usage, kDown, why) && Key(usage, kUp, why);
    if (shift) pressed = Key(kLeftShift, kUp, why) && pressed;
    usleep(4000);
    return pressed;
}

// The key a character is on a US keyboard, and whether it takes Shift.
static BOOL KeyFor(unichar c, uint32_t *usage, BOOL *shift) {
    *shift = NO;
    if (c >= 'a' && c <= 'z') { *usage = 4 + (c - 'a'); return YES; }
    if (c >= 'A' && c <= 'Z') { *usage = 4 + (c - 'A'); *shift = YES; return YES; }
    if (c >= '1' && c <= '9') { *usage = 30 + (c - '1'); return YES; }
    if (c == '0') { *usage = 39; return YES; }
    static const unichar shiftedDigits[] = {'!', '@', '#', '$', '%', '^', '&', '*', '(', ')'};
    for (uint32_t i = 0; i < 10; i++) {
        if (c == shiftedDigits[i]) { *usage = 30 + i; *shift = YES; return YES; }
    }
    // 96 is the backtick, whose tilde shares its key.
    static const struct { unichar plain, shifted; uint32_t usage; } keys[] = {
        {'\n', 0, 40}, {'\b', 0, 42}, {'\t', 0, 43}, {' ', 0, 44}, {'-', '_', 45}, {'=', '+', 46}, {'[', '{', 47},
        {']', '}', 48}, {'\\', '|', 49}, {';', ':', 51}, {'\'', '"', 52}, {96, '~', 53}, {',', '<', 54},
        {'.', '>', 55}, {'/', '?', 56},
    };
    for (size_t i = 0; i < sizeof keys / sizeof keys[0]; i++) {
        if (c == keys[i].plain) { *usage = keys[i].usage; return YES; }
        if (keys[i].shifted && c == keys[i].shifted) { *usage = keys[i].usage; *shift = YES; return YES; }
    }
    return NO;
}

static NSDictionary *Type(NSString *text) {
    uint32_t usage;
    BOOL shift;
    for (NSUInteger i = 0; i < text.length; i++) {
        if (!KeyFor([text characterAtIndex:i], &usage, &shift)) {
            return @{@"ok": @NO, @"error": @"That text has characters with no key.", @"untypeable": @YES};
        }
    }
    NSString *why = nil;
    for (NSUInteger i = 0; i < text.length; i++) {
        KeyFor([text characterAtIndex:i], &usage, &shift);
        if (!Press(usage, shift, &why)) return Failure(why);
    }
    return @{@"ok": @YES};
}

static NSDictionary *Paste(void) {
    NSString *why = nil;
    BOOL pasted = Key(kLeftCommand, kDown, &why) && Key(kV, kDown, &why) && Key(kV, kUp, &why);
    pasted = Key(kLeftCommand, kUp, &why) && pasted;
    return pasted ? @{@"ok": @YES} : Failure(why);
}

static NSDictionary *Button(NSString *name) {
    ButtonMessage message = (ButtonMessage)Function("IndigoHIDMessageForButton");
    if (!message) return Failure(@"This Xcode's simulator takes no button presses Akyba can send.");
    NSDictionary *sources = @{@"home": @0x0, @"lock": @0x1, @"side-button": @0xbb8, @"siri": @0x400002};
    NSNumber *source = [name isKindOfClass:NSString.class] ? sources[name] : nil;
    if (!source) return Failure(@"There's no such button.");
    NSString *why = nil;
    if (!Send(message(source.intValue, kDown, kButtonTarget), &why)) return Failure(why);
    usleep(100000);
    if (!Send(message(source.intValue, kUp, kButtonTarget), &why)) return Failure(why);
    return @{@"ok": @YES};
}

static NSDictionary *Swipe(double x, double y, double x2, double y2, double duration) {
    if (!OnScreen(x, y) || !OnScreen(x2, y2)) return Failure(@"That point is off the simulator's screen.");
    if (!(duration >= 0 && duration <= 10)) return Failure(@"A swipe takes at most ten seconds.");
    NSString *why = nil;
    // A step every 16 ms, as often as the screen draws, and at least a few so it reads as a swipe.
    int steps = MAX(4, (int)(duration / 0.016));
    useconds_t pause = (useconds_t)(duration * 1e6 / steps);
    for (int step = 0; step <= steps; step++) {
        double t = (double)step / steps;
        if (!Touch(x + (x2 - x) * t, y + (y2 - y) * t, kDown, &why)) return Failure(why);
        usleep(pause);
    }
    if (!Touch(x2, y2, kUp, &why)) return Failure(why);
    return @{@"ok": @YES};
}

// Accessibility: macOS's AXPTranslator turns the simulator's accessibility into Mac elements, and
// asks its delegate, for each request, to carry it to the device and back.
@interface AccessibilityBridge : NSObject
@end

@implementation AccessibilityBridge
- (id)accessibilityTranslationDelegateBridgeCallbackWithToken:(NSString *)token {
    return ^id(id request) {
        dispatch_semaphore_t answered = dispatch_semaphore_create(0);
        __block id response = nil;
        void (^completion)(id) = ^(id answer) {
            response = answer;
            dispatch_semaphore_signal(answered);
        };
        ((void (*)(id, SEL, id, dispatch_queue_t, id))objc_msgSend)(gDevice,
            NSSelectorFromString(@"sendAccessibilityRequestAsync:completionQueue:completionHandler:"), request, gQueue,
            completion);
        dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC));
        if (response) return response;
        Class empty = NSClassFromString(@"AXPTranslatorResponse");
        return ((id (*)(id, SEL))objc_msgSend)(empty, NSSelectorFromString(@"emptyResponse"));
    };
}

- (NSRect)accessibilityTranslationConvertPlatformFrameToSystem:(NSRect)rect withToken:(NSString *)token {
    return rect;
}

- (id)accessibilityTranslationRootParentWithToken:(NSString *)token {
    return nil;
}
@end

static NSString *const kToken = @"akyba";
static id gTranslator;
static AccessibilityBridge *gBridge;

static id Translator(void) {
    if (gTranslator) return gTranslator;
    if (!dlopen("/System/Library/PrivateFrameworks/AccessibilityPlatformTranslation.framework/"
                "AccessibilityPlatformTranslation", RTLD_NOW)) {
        return nil;
    }
    Class translatorClass = NSClassFromString(@"AXPTranslator");
    if (![translatorClass respondsToSelector:NSSelectorFromString(@"sharedInstance")]) return nil;
    id translator = ((id (*)(id, SEL))objc_msgSend)(translatorClass, NSSelectorFromString(@"sharedInstance"));
    gBridge = [AccessibilityBridge new];
    @try {
        [translator setValue:gBridge forKey:@"bridgeTokenDelegate"];
        [translator setValue:@YES forKey:@"supportsDelegateTokens"];
        [translator setValue:@YES forKey:@"accessibilityEnabled"];
    } @catch (id exception) {
        return nil;
    }
    gTranslator = translator;
    return translator;
}

static NSString *Text(id element, NSString *key) {
    id value = nil;
    @try {
        value = [element valueForKey:key];
    } @catch (id exception) {
        return nil;
    }
    if ([value isKindOfClass:NSAttributedString.class]) value = [value string];
    if (!value || value == NSNull.null) return nil;
    NSString *text = [value description];
    return text.length ? text : nil;
}

static void Stamp(id translation) {
    @try {
        [translation setValue:kToken forKey:@"bridgeDelegateToken"];
    } @catch (id exception) {
    }
}

static NSRect FrameOf(id element) {
    return [element respondsToSelector:@selector(accessibilityFrame)] ? [element accessibilityFrame] : NSZeroRect;
}

// What's been found: every element once, and the frames of those without children, which the
// search by points skips.
@interface Found : NSObject
@property (strong) NSMutableSet *seen;
@property (strong) NSMutableArray *leaves;
@property int budget;
@end

@implementation Found
@end

static NSDictionary *Walk(id element, int depth, Found *found) {
    if (found.budget <= 0 || depth > 60 || !element) return nil;
    NSValue *key = [NSValue valueWithNonretainedObject:element];
    if ([found.seen containsObject:key]) return nil;
    [found.seen addObject:key];
    found.budget -= 1;
    @try {
        Stamp([element valueForKey:@"translation"]);
    } @catch (id exception) {
    }
    NSRect frame = FrameOf(element);
    NSMutableArray *children = [NSMutableArray array];
    NSArray *kids = [element respondsToSelector:@selector(accessibilityChildren)] ? [element accessibilityChildren] : nil;
    for (id child in kids ?: @[]) {
        NSDictionary *walked = Walk(child, depth + 1, found);
        if (walked) [children addObject:walked];
    }
    if (children.count == 0) [found.leaves addObject:[NSValue valueWithRect:frame]];
    NSMutableDictionary *node = [NSMutableDictionary dictionary];
    node[@"role"] = Text(element, @"accessibilityRole") ?: @"";
    node[@"label"] = Text(element, @"accessibilityLabel") ?: NSNull.null;
    node[@"value"] = Text(element, @"accessibilityValue") ?: NSNull.null;
    node[@"id"] = Text(element, @"accessibilityIdentifier") ?: NSNull.null;
    node[@"frame"] = @[@(frame.origin.x), @(frame.origin.y), @(frame.size.width), @(frame.size.height)];
    node[@"children"] = children;
    return node;
}

static BOOL Covered(NSArray *leaves, CGPoint point) {
    for (NSValue *leaf in leaves) {
        if (NSPointInRect(point, leaf.rectValue)) return YES;
    }
    return NO;
}

static NSDictionary *Describe(void) {
    id translator = Translator();
    if (!translator || ![gDevice respondsToSelector:NSSelectorFromString(
                           @"sendAccessibilityRequestAsync:completionQueue:completionHandler:")]) {
        return Failure(@"This Mac can't read the simulator's screen as text.");
    }
    // Just after a boot or a launch the simulator may not answer yet: a few tries, half a second apart.
    id application = nil;
    for (int attempt = 0; attempt < 6 && !application; attempt++) {
        if (attempt > 0) usleep(500000);
        application = ((id (*)(id, SEL, uint32_t, id))objc_msgSend)(translator,
            NSSelectorFromString(@"frontmostApplicationWithDisplayId:bridgeDelegateToken:"), 0, kToken);
    }
    if (!application) return Failure(@"The simulator has nothing on screen yet. Try again in a moment.");
    Stamp(application);
    SEL toElement = NSSelectorFromString(@"macPlatformElementFromTranslation:");
    id root = ((id (*)(id, SEL, id))objc_msgSend)(translator, toElement, application);
    Found *found = [Found new];
    found.seen = [NSMutableSet set];
    found.leaves = [NSMutableArray array];
    found.budget = 600;
    NSMutableDictionary *tree = [Walk(root, 0, found) mutableCopy];
    if (!tree) return Failure(@"The simulator has nothing on screen yet. Try again in a moment.");
    // Lists and collections often keep their rows out of the walk: points across the screen are
    // asked what's under them, skipping what's already found, and what's new joins the tree.
    NSMutableArray *children = [tree[@"children"] mutableCopy];
    SEL atPoint = NSSelectorFromString(@"objectAtPoint:displayId:bridgeDelegateToken:");
    int probes = 400;
    for (double y = 12; y < gHeight && probes > 0; y += 32) {
        for (double x = 12; x < gWidth && probes > 0; x += 32) {
            CGPoint point = CGPointMake(x, y);
            if (Covered(found.leaves, point)) continue;
            probes--;
            NSRect spot = NSMakeRect(x - 16, y - 16, 32, 32);
            id hit = ((id (*)(id, SEL, CGPoint, uint32_t, id))objc_msgSend)(translator, atPoint, point, 0, kToken);
            if (!hit) {
                [found.leaves addObject:[NSValue valueWithRect:spot]];
                continue;
            }
            Stamp(hit);
            id element = ((id (*)(id, SEL, id))objc_msgSend)(translator, toElement, hit);
            NSRect frame = FrameOf(element);
            // The whole screen is the app itself, the root already.
            if (!element || (frame.size.width >= gWidth - 1 && frame.size.height >= gHeight - 1)) {
                [found.leaves addObject:[NSValue valueWithRect:spot]];
                continue;
            }
            NSDictionary *walked = Walk(element, 1, found);
            if (walked) {
                [children addObject:walked];
            } else {
                [found.leaves addObject:[NSValue valueWithRect:frame.size.width > 0 ? frame : spot]];
            }
        }
    }
    tree[@"children"] = children;
    return @{@"ok": @YES, @"tree": tree};
}

static double Number(NSDictionary *command, NSString *key, double otherwise) {
    id value = command[key];
    return [value isKindOfClass:NSNumber.class] ? [value doubleValue] : otherwise;
}

static NSDictionary *Run(NSDictionary *command) {
    NSString *what = command[@"do"];
    if (![what isKindOfClass:NSString.class]) return Failure(@"That isn't a command.");
    if (!Booted()) return Failure(@"That simulator isn't running any more.");
    if ([what isEqualToString:@"describe"]) return Describe();
    double x = Number(command, @"x", NAN), y = Number(command, @"y", NAN);
    NSString *why = nil;
    if ([what isEqualToString:@"tap"]) {
        if (!OnScreen(x, y)) return Failure(@"That point is off the simulator's screen.");
        if (!Touch(x, y, kDown, &why)) return Failure(why);
        usleep(60000);
        return Touch(x, y, kUp, &why) ? @{@"ok": @YES} : Failure(why);
    }
    if ([what isEqualToString:@"touch"]) {
        if (!OnScreen(x, y)) return Failure(@"That point is off the simulator's screen.");
        int32_t phase = [command[@"phase"] isEqual:@"up"] ? kUp : kDown;
        return Touch(x, y, phase, &why) ? @{@"ok": @YES} : Failure(why);
    }
    if ([what isEqualToString:@"swipe"]) {
        return Swipe(x, y, Number(command, @"x2", NAN), Number(command, @"y2", NAN), Number(command, @"duration", 0.3));
    }
    if ([what isEqualToString:@"button"]) return Button(command[@"button"]);
    if ([what isEqualToString:@"type"]) {
        NSString *text = command[@"text"];
        return [text isKindOfClass:NSString.class] ? Type(text) : Failure(@"There's no text to type.");
    }
    if ([what isEqualToString:@"paste"]) return Paste();
    return Failure(@"That isn't a command.");
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        if (argc != 4) {
            fprintf(stderr, "usage: akyba-sim <udid> <width> <height>\n");
            return 2;
        }
        gQueue = dispatch_queue_create("akyba-sim", DISPATCH_QUEUE_SERIAL);
        gWidth = atof(argv[2]);
        gHeight = atof(argv[3]);
        gDevice = FindDevice(@(argv[1]));
        BOOL ready = gDevice && gWidth > 0 && gHeight > 0;
        Answer(ready ? @{@"ok": @YES} : Failure(@"Akyba can't find that simulator. Is Xcode installed?"));
        if (!ready) return 1;
        char *line = NULL;
        size_t size = 0;
        while (getline(&line, &size, stdin) > 0) {
            @autoreleasepool {
                NSData *data = [NSData dataWithBytes:line length:strlen(line)];
                id command = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
                Answer([command isKindOfClass:NSDictionary.class] ? Run(command) : Failure(@"That isn't a command."));
            }
        }
        free(line);
    }
    return 0;
}
