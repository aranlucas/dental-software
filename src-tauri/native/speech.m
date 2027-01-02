// Local microphone capture for the macOS main window. All session transitions,
// including recognizer callbacks, are serialized on the AppKit main queue.
#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <Speech/Speech.h>
#import <stdlib.h>
#import <string.h>

API_AVAILABLE(macos(10.15))
@interface EnamelCapture : NSObject
@property(copy) NSString *nonce;
@property(copy) NSString *owner;
@property(copy) NSString *state;
@property(copy) NSString *failure;
@property(copy) NSString *text;
@property(strong) AVAudioEngine *engine;
@property(strong) SFSpeechRecognizer *recognizer;
@property(strong) SFSpeechAudioBufferRecognitionRequest *request;
@property(strong) SFSpeechRecognitionTask *task;
@property BOOL tapped;
@property BOOL command;
@property CFTimeInterval heartbeat;
- (void)cancel;
- (void)fail:(NSString *)reason;
- (void)authorize;
- (void)finish;
- (void)watch;
@end

static EnamelCapture *current API_AVAILABLE(macos(10.15));

@implementation EnamelCapture
- (BOOL)live {
    return self == current && NSApp.isActive &&
           NSProcessInfo.processInfo.systemUptime - self.heartbeat <= 4;
}

- (void)stopInput {
    AVAudioEngine *engine = self.engine;
    self.engine = nil;
    [engine stop];
    if (self.tapped) {
        self.tapped = NO;
        [engine.inputNode removeTapOnBus:0];
    }
}

- (void)close {
    [self stopInput];
    [self.task cancel];
    self.task = nil;
    self.request = nil;
    self.recognizer = nil;
}

- (void)cancel {
    self.state = @"closed";
    self.text = nil;
    [self close];
    if (current == self) current = nil;
}

- (void)fail:(NSString *)reason {
    self.state = @"failed";
    self.failure = reason;
    self.text = nil;
    [self close];
}

// Unresponsive webviews, lost focus and the 90 second limit stop audio even
// if JavaScript cannot deliver a cancellation.
- (void)watch {
    __weak EnamelCapture *weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        EnamelCapture *capture = weakSelf;
        if (!capture || capture != current) return;
        if (!capture.live) {
            [capture cancel];
            return;
        }
        [capture watch];
    });
    if (![self.state isEqual:@"reserved"]) return;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 90 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        EnamelCapture *capture = weakSelf;
        if (capture && capture == current) [capture cancel];
    });
    self.state = @"ready";
}

- (void)finish {
    if (![self.state isEqual:@"listening"]) return;
    self.state = @"finishing";
    [self stopInput];
    [self.request endAudio];
    __weak EnamelCapture *weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 6 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        EnamelCapture *capture = weakSelf;
        if (capture && capture == current && [capture.state isEqual:@"finishing"]) {
            [capture fail:@"no-speech"];
        }
    });
}

- (void)receive:(SFSpeechRecognitionResult *)result error:(NSError *)error {
    if (!self.live || (![self.state isEqual:@"listening"] && ![self.state isEqual:@"finishing"])) return;
    if (result.isFinal) {
        NSString *text = result.bestTranscription.formattedString;
        if (!text.length || [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding] > 20000) {
            [self fail:text.length ? @"too-long" : @"no-speech"];
            return;
        }
        self.text = text;
        self.state = @"final";
        [self close];
    } else if (error) {
        [self fail:@"recognition"];
    }
}

- (void)listen {
    if (!self.live || ![self.state isEqual:@"permission"]) return;
    if (!self.recognizer.supportsOnDeviceRecognition || !self.recognizer.available) {
        [self fail:@"service-not-allowed"];
        return;
    }
    if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] != AVAuthorizationStatusAuthorized ||
        [SFSpeechRecognizer authorizationStatus] != SFSpeechRecognizerAuthorizationStatusAuthorized) {
        [self fail:@"not-allowed"];
        return;
    }

    SFSpeechAudioBufferRecognitionRequest *request = [SFSpeechAudioBufferRecognitionRequest new];
    request.requiresOnDeviceRecognition = YES;
    request.shouldReportPartialResults = NO;
    request.taskHint = self.command ? SFSpeechRecognitionTaskHintSearch : SFSpeechRecognitionTaskHintDictation;
    if (self.command) {
        request.contextualStrings = @[@"tooth", @"depth", @"bleeding", @"margin", @"plaque",
                                       @"calculus", @"lingual", @"facial", @"suppuration"];
    }
    if (!request.requiresOnDeviceRecognition) {
        [self fail:@"service-not-allowed"];
        return;
    }
    self.request = request;
    __weak EnamelCapture *weakSelf = self;
    @try {
        self.engine = [AVAudioEngine new];
        AVAudioInputNode *input = self.engine.inputNode;
        AVAudioFormat *format = [input outputFormatForBus:0];
        if (format.sampleRate <= 0 || format.channelCount == 0) {
            [self fail:@"audio-capture"];
            return;
        }
        self.task = [self.recognizer recognitionTaskWithRequest:request
            resultHandler:^(SFSpeechRecognitionResult *result, NSError *error) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    [weakSelf receive:result error:error];
                });
            }];
        if (!self.task) {
            [self fail:@"service-not-allowed"];
            return;
        }
        [input installTapOnBus:0 bufferSize:1024 format:format
            block:^(AVAudioPCMBuffer *buffer, AVAudioTime * __unused time) {
                [request appendAudioPCMBuffer:buffer];
            }];
        self.tapped = YES;
        [self.engine prepare];
        if (![self.engine startAndReturnError:NULL]) {
            [self fail:@"audio-capture"];
            return;
        }
        self.state = @"listening";
    } @catch (NSException *exception) {
        [self fail:@"audio-capture"];
    }
}

- (void)microphone {
    if (!self.live || ![self.state isEqual:@"permission"]) return;
    if ([SFSpeechRecognizer authorizationStatus] != SFSpeechRecognizerAuthorizationStatusAuthorized) {
        [self fail:@"not-allowed"];
        return;
    }
    NSLocale *locale = [NSLocale localeWithLocaleIdentifier:@"en-US"];
    self.recognizer = [[SFSpeechRecognizer alloc] initWithLocale:locale];
    if (!self.recognizer.supportsOnDeviceRecognition || !self.recognizer.available) {
        [self fail:@"service-not-allowed"];
        return;
    }
    if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] != AVAuthorizationStatusNotDetermined) {
        [self listen];
        return;
    }
    __weak EnamelCapture *weakSelf = self;
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL __unused granted) {
        dispatch_async(dispatch_get_main_queue(), ^{ [weakSelf listen]; });
    }];
}

- (void)authorize {
    if (!self.live || ![self.state isEqual:@"ready"]) return;
    self.state = @"permission";
    if ([SFSpeechRecognizer authorizationStatus] != SFSpeechRecognizerAuthorizationStatusNotDetermined) {
        [self microphone];
        return;
    }
    __weak EnamelCapture *weakSelf = self;
    [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus __unused status) {
        dispatch_async(dispatch_get_main_queue(), ^{ [weakSelf microphone]; });
    }];
}
@end
API_AVAILABLE(macos(10.15))
static NSDictionary *transition(NSString *action, NSString *nonce, NSString *owner, BOOL command) {
    NSDictionary *closed = @{@"state":@"closed"};
    if ([action isEqual:@"cancel"]) {
        if ([current.nonce isEqual:nonce]) [current cancel];
        return closed;
    }
    if ([action isEqual:@"reserve"]) {
        if (!NSApp.isActive) return closed;
        if (current) return @{@"state":@"failed", @"error":@"busy"};
        // Reserving an identity does not request permission or start recording.
        current = [EnamelCapture new];
        current.nonce = nonce;
        current.owner = owner;
        current.command = command;
        current.state = @"reserved";
        current.heartbeat = NSProcessInfo.processInfo.systemUptime;
        [current watch];
        return @{@"state":@"ready"};
    }
    if (![current.nonce isEqual:nonce] || ![current.owner isEqual:owner]) return closed;
    if (!current.live) {
        [current cancel];
        return closed;
    }
    current.heartbeat = NSProcessInfo.processInfo.systemUptime;
    if ([action isEqual:@"start"]) [current authorize];
    if ([action isEqual:@"finish"]) [current finish];
    if ([current.state isEqual:@"final"] || [current.state isEqual:@"failed"]) {
        NSDictionary *reply = current.text ? @{@"state":@"final", @"text":current.text}
                                          : @{@"state":@"failed", @"error":current.failure};
        [current cancel];
        return reply;
    }
    return @{@"state":current.state};
}

// The Rust bridge owns the returned string until enamel_speech_free.
// Never log errors, audio or transcripts to the desktop console.
char *enamel_speech(const char *op, const char *key, const char *identity, int command) {
    @autoreleasepool {
        __block char *reply = NULL;
        void (^work)(void) = ^{
            @autoreleasepool {
                @try {
                    if (@available(macOS 10.15, *)) {
                        // An unbundled development binary may not contain privacy strings.
                        // Never ask the OS for permission in that case.
                        NSBundle *bundle = NSBundle.mainBundle;
                        if (!strcmp(op, "reserve") &&
                            (![bundle objectForInfoDictionaryKey:@"NSMicrophoneUsageDescription"] ||
                             ![bundle objectForInfoDictionaryKey:@"NSSpeechRecognitionUsageDescription"])) return;
                        NSDictionary *result = transition(@(op), @(key), @(identity), command != 0);
                        NSData *json = [NSJSONSerialization dataWithJSONObject:result options:0 error:NULL];
                        if (json.length) reply = strndup(json.bytes, json.length);
                    }
                } @catch (NSException *exception) {
                    if (@available(macOS 10.15, *)) [current cancel];
                }
            }
        };
        if (NSThread.isMainThread) work();
        else dispatch_sync(dispatch_get_main_queue(), work);
        return reply;
    }
}
void enamel_speech_free(char *reply) {
    free(reply);
}
void enamel_speech_interrupt(void) {
    void (^stop)(void) = ^{
        if (@available(macOS 10.15, *)) [current cancel];
    };
    if (NSThread.isMainThread) stop();
    else dispatch_async(dispatch_get_main_queue(), stop);
}
