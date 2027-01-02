// In-process state tests. Never request permission, open a device or use a
// recognizer. The only simulated AppKit state is window foreground status.
#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <Speech/Speech.h>
#import <assert.h>

@interface MockForeground : NSObject
@property BOOL isActive;
@end
@implementation MockForeground
@end
static MockForeground *foreground;
#define NSApp foreground
#import "speech.m"
#undef NSApp

int main(void) {
    @autoreleasepool {
        if (@available(macOS 10.15, *)) {
            foreground = [MockForeground new];
            foreground.isActive = YES;
            assert([transition(@"reserve", @"one", @"A", YES)[@"state"] isEqual:@"ready"]);
            assert(current.command && !current.engine && !current.task);
            EnamelCapture *old = current;
            assert([transition(@"reserve", @"two", @"A", NO)[@"error"] isEqual:@"busy"]);
            assert([transition(@"poll", @"one", @"B", NO)[@"state"] isEqual:@"closed"]);
            assert([transition(@"poll", @"other", @"A", NO)[@"state"] isEqual:@"closed"]);
            transition(@"cancel", @"two", @"", NO);
            assert(current == old);
            transition(@"cancel", @"one", @"", NO);
            assert(!current && !old.text);
            assert([transition(@"start", @"one", @"A", NO)[@"state"] isEqual:@"closed"]);
            transition(@"reserve", @"three", @"B", NO);
            assert(!old.live && current.live);
            old.state = @"permission";
            [old microphone]; // Late callback exits before any system request.
            assert([current.state isEqual:@"ready"]);
            current.text = @"Fictional | \n 456 \" + ß";
            current.state = @"final";
            assert([transition(@"poll", @"three", @"A", NO)[@"state"] isEqual:@"closed"]);
            char *result = enamel_speech("poll", "three", "B", 0);
            assert(result);
            NSData *data = [NSData dataWithBytes:result length:strlen(result)];
            NSDictionary *reply = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
            enamel_speech_free(result);
            assert([reply[@"state"] isEqual:@"final"]);
            assert([reply[@"text"] isEqual:@"Fictional | \n 456 \" + ß"]);
            assert(!current);
            assert([transition(@"poll", @"three", @"B", NO)[@"state"] isEqual:@"closed"]);
            transition(@"reserve", @"four", @"B", NO);
            [current fail:@"audio-capture"];
            assert([transition(@"poll", @"four", @"B", NO)[@"error"] isEqual:@"audio-capture"]);
            assert(!current);
            transition(@"reserve", @"five", @"A", NO);
            current.text = @"Fictional";
            current.state = @"final";
            foreground.isActive = NO;
            assert([transition(@"poll", @"five", @"A", NO)[@"state"] isEqual:@"closed"]);
            assert(!current);
            assert([transition(@"reserve", @"six", @"A", NO)[@"state"] isEqual:@"closed"]);
            foreground.isActive = YES;
            transition(@"reserve", @"seven", @"A", NO);
            current.heartbeat -= 5;
            assert(!current.live);
            assert([transition(@"poll", @"seven", @"A", NO)[@"state"] isEqual:@"closed"]);
            assert(!current);
            transition(@"reserve", @"eight", @"A", NO);
            enamel_speech_interrupt();
            assert(!current);
        }
    }
    return 0;
}
