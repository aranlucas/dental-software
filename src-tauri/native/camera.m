// Video-only capture for the main macOS workspace. Operations run on a
// private serial queue. Neither this bridge nor the WebView writes a movie.
#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreImage/CoreImage.h>
#import <CoreVideo/CoreVideo.h>
#import <ImageIO/ImageIO.h>
#import <stdlib.h>
#import <string.h>

static dispatch_queue_t cameraQueue(void) {
    static dispatch_queue_t queue;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        queue = dispatch_queue_create("com.enamel.camera", DISPATCH_QUEUE_SERIAL);
    });
    return queue;
}

static NSTimeInterval ticks(void) { return NSProcessInfo.processInfo.systemUptime; }

static NSDictionary *closed(void) { return @{@"state":@"closed"}; }

// An independent reference to the latest buffer and the last two *presented*
// frames lets a freeze click claim exactly the frame on the screen even while
// a new preview is in flight. No FIFO of camera samples is kept.
API_AVAILABLE(macos(10.15))
@interface EnamelCamera : NSObject<AVCaptureVideoDataOutputSampleBufferDelegate>
@property(copy) NSString *nonce;
@property(copy) NSString *owner;
@property(copy) NSString *state;
@property(strong) AVCaptureSession *session;
@property(strong) AVCaptureVideoDataOutput *output;
@property(strong) CIContext *renderer;
@property(strong) CIImage *latest;
@property(strong) CIImage *shown;
@property(strong) CIImage *previous;
@property(copy) NSArray *choices;
@property(copy) NSString *chosen;
@property NSInteger sequence;
@property BOOL ended;
@property NSTimeInterval heartbeat;
@property NSTimeInterval created;
@property NSTimeInterval lastFrame;
@end

static EnamelCamera *activeCamera API_AVAILABLE(macos(10.15));

API_AVAILABLE(macos(10.15))
@implementation EnamelCamera
- (void)close {
    @synchronized (self) {
        self.ended = YES;
        self.latest = nil;
    }
    self.state = @"closed";
    self.shown = nil;
    self.previous = nil;
    self.choices = nil;
    self.chosen = nil;
    [self.output setSampleBufferDelegate:nil queue:NULL];
    if (self.session.running) [self.session stopRunning];
    self.output = nil;
    self.session = nil;
    self.renderer = nil;
    if (activeCamera == self) activeCamera = nil;
}
- (BOOL)expired {
    NSTimeInterval now = ticks();
    return self.ended || now - self.heartbeat > 6 || now - self.created > 300 ||
        ([self.state isEqual:@"live"] && now - self.lastFrame > 5);
}
- (void)watch {
    __weak EnamelCamera *weak = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), cameraQueue(), ^{
        EnamelCamera *camera = weak;
        if (!camera || activeCamera != camera) return;
        if ([camera expired]) [camera close];
        else [camera watch];
    });
}
- (void)captureOutput:(AVCaptureOutput *)output didOutputSampleBuffer:(CMSampleBufferRef)sample
       fromConnection:(AVCaptureConnection *)connection {
    @autoreleasepool {
        CVPixelBufferRef buffer = CMSampleBufferGetImageBuffer(sample);
        if (!buffer || !CMSampleBufferIsValid(sample) || !CMSampleBufferDataIsReady(sample)) return;
        size_t width = CVPixelBufferGetWidth(buffer), height = CVPixelBufferGetHeight(buffer);
        if (width < 64 || height < 64 || width > 4096 || height > 4096 || width*height > 10000000) return;
        CIImage *frame = [CIImage imageWithCVPixelBuffer:buffer];
        @synchronized (self) {
            if (self.ended) return;
            self.latest = frame;
            self.lastFrame = ticks();
        }
    }
}
- (NSString *)encode:(CIImage *)image preview:(BOOL)preview {
    if (!image) return nil;
    CGRect rect = image.extent;
    if (CGRectIsEmpty(rect) || CGRectIsInfinite(rect)) return nil;
    CGFloat w=rect.size.width, h=rect.size.height;
    CGFloat factor = preview ? MIN(1.0,720.0/MAX(w,h)) : MIN(1.0,MIN(2560.0/MAX(w,h),sqrt(1600000.0/(w*h))));
    if (factor<1.0) {
        image=[image imageByApplyingTransform:CGAffineTransformMakeScale(factor,factor)];
        rect=CGRectMake(0,0,floor(w*factor),floor(h*factor));
    }
    if (!self.renderer) self.renderer = [CIContext contextWithOptions:@{kCIContextCacheIntermediates:@NO}];
    CGColorSpaceRef color=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (!color) return nil;
    CGImageRef rgb=[self.renderer createCGImage:image fromRect:rect format:kCIFormatRGBA8 colorSpace:color];
    CGColorSpaceRelease(color);
    if (!rgb) return nil;
    NSMutableData *data=[NSMutableData data];
    CGImageDestinationRef target=CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data,preview?CFSTR("public.jpeg"):CFSTR("public.png"),1,NULL);
    BOOL saved=NO;
    if (target) {
        NSDictionary *options=preview?@{(__bridge NSString *)kCGImageDestinationLossyCompressionQuality:@0.76}:@{};
        CGImageDestinationAddImage(target,rgb,(__bridge CFDictionaryRef)options);
        saved=CGImageDestinationFinalize(target);
        CFRelease(target);
    }
    CGImageRelease(rgb);
    if (!saved || data.length>7*1024*1024) return nil;
    return [data base64EncodedStringWithOptions:0];
}
- (NSDictionary *)preview {
    CIImage *image;
    @synchronized (self) { image=self.latest; }
    if (!image || self.shown == image) return @{@"state":@"waiting"};
    NSString *jpeg=[self encode:image preview:YES];
    if (!jpeg) return @{@"error":@"render"};
    self.previous=self.shown;
    self.shown=image;
    self.sequence++;
    return @{@"state":@"live",@"serial":@(self.sequence),@"jpeg":jpeg,@"devices":self.choices?:@[],@"device":self.chosen?:@""};
}
- (NSDictionary *)snapshot:(NSInteger)serial {
    CIImage *frame = serial>0 && serial==self.sequence ? self.shown :
        (serial>0 && serial==self.sequence-1 ? self.previous : nil);
    if (!frame) return @{@"error":@"changed"};
    NSString *png=[self encode:frame preview:NO];
    if (!png) return @{@"error":@"render"};
    CGSize size=frame.extent.size;
    return @{@"state":@"still",@"serial":@(serial),@"png":png,@"width":@(size.width),@"height":@(size.height)};
}
- (void)authorize {
    AVAuthorizationStatus access=[AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
    if (access == AVAuthorizationStatusAuthorized) { self.state=@"ready"; return; }
    if (access != AVAuthorizationStatusNotDetermined) { self.state=@"denied"; return; }
    self.state=@"permission";
    __weak EnamelCamera *weak=self;
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted) {
        dispatch_async(cameraQueue(), ^{
            EnamelCamera *camera=weak;
            if (camera && activeCamera==camera && ![camera expired]) camera.state=granted?@"ready":@"denied";
        });
    }];
}
// Device identifiers stay in this process. The workspace uses random aliases
// which last only for this run and cannot silently select a different device.
- (BOOL)start:(NSString *)choice height:(int)height {
    if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo]!=AVAuthorizationStatusAuthorized) return NO;
    AVCaptureDeviceType external;
    if (@available(macOS 14.0,*)) {
        external=AVCaptureDeviceTypeExternal;
    } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        external=AVCaptureDeviceTypeExternalUnknown;
#pragma clang diagnostic pop
    }
    NSArray *types=@[AVCaptureDeviceTypeBuiltInWideAngleCamera,external];
    AVCaptureDeviceDiscoverySession *discovery=[AVCaptureDeviceDiscoverySession discoverySessionWithDeviceTypes:types mediaType:AVMediaTypeVideo position:AVCaptureDevicePositionUnspecified];
    static NSMutableDictionary *aliases;
    if (!aliases) aliases=[NSMutableDictionary dictionary];
    NSMutableArray *names=[NSMutableArray array];
    AVCaptureDevice *selected=nil;
    AVCaptureDevice *defaultDevice=[AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
    for (AVCaptureDevice *d in discovery.devices) {
        NSString *key=d.uniqueID;
        if (!key.length || !d.connected) continue;
        NSString *alias=aliases[key];
        if (!alias) { alias=NSUUID.UUID.UUIDString; aliases[key]=alias; }
        [names addObject:@{@"id":alias,@"label":d.localizedName?:@"Camera"}];
        if ((choice.length && [alias isEqual:choice]) ||
            (!choice.length && [d.uniqueID isEqual:defaultDevice.uniqueID])) {
            selected=d;
            self.chosen=alias;
        }
    }
    if (!selected) return NO;
    self.choices=names;
    NSError *error=nil;
    AVCaptureDeviceInput *input=[AVCaptureDeviceInput deviceInputWithDevice:selected error:&error];
    if (!input || error) return NO;
    AVCaptureSession *session=[AVCaptureSession new];
    if (![session canAddInput:input]) return NO;
    [session addInput:input];
    AVCaptureSessionPreset target=height==1080 ? AVCaptureSessionPreset1920x1080 :
        height==480 ? AVCaptureSessionPreset640x480 : AVCaptureSessionPreset1280x720;
    if ([session canSetSessionPreset:target]) session.sessionPreset=target;
    else if ([session canSetSessionPreset:AVCaptureSessionPreset1280x720]) session.sessionPreset=AVCaptureSessionPreset1280x720;
    else if ([session canSetSessionPreset:AVCaptureSessionPreset640x480]) session.sessionPreset=AVCaptureSessionPreset640x480;
    else return NO;
    AVCaptureVideoDataOutput *output=[AVCaptureVideoDataOutput new];
    output.alwaysDiscardsLateVideoFrames=YES;
    output.videoSettings=@{(NSString *)kCVPixelBufferPixelFormatTypeKey:@(kCVPixelFormatType_32BGRA)};
    if (![session canAddOutput:output]) return NO;
    [session addOutput:output];
    AVCaptureConnection *connection=[output connectionWithMediaType:AVMediaTypeVideo];
    if (!connection) return NO;
    if (connection.isVideoMirroringSupported) {
        connection.automaticallyAdjustsVideoMirroring=NO;
        connection.videoMirrored=NO;
    }
    [output setSampleBufferDelegate:self queue:dispatch_queue_create("com.enamel.camera.samples",DISPATCH_QUEUE_SERIAL)];
    self.session=session;
    self.output=output;
    self.lastFrame=ticks();
    [session startRunning];
    if (!session.running) return NO;
    self.state=@"live";
    return YES;
}
@end
API_AVAILABLE(macos(10.15))
static NSDictionary *step(NSString *op,NSString *nonce,NSString *owner,NSString *device,int height,int serial) {
    EnamelCamera *camera=activeCamera;
    if (camera && [camera expired]) { [camera close]; camera=nil; }
    if ([op isEqual:@"cancel"]) {
        if ([camera.nonce isEqual:nonce]) [camera close];
        return closed();
    }
    if ([op isEqual:@"reserve"]) {
        if (camera) return @{@"error":@"busy"};
        camera=[EnamelCamera new];
        activeCamera=camera;
        camera.nonce=nonce;
        camera.owner=owner;
        camera.heartbeat=camera.created=ticks();
        [camera watch];
        [camera authorize];
        return @{@"state":camera.state};
    }
    if (!camera || ![camera.nonce isEqual:nonce]) return closed();
    if (![camera.owner isEqual:owner]) { [camera close]; return closed(); }
    camera.heartbeat=ticks();
    if ([op isEqual:@"poll"] && ![camera.state isEqual:@"live"]) return @{@"state":camera.state};
    if ([op isEqual:@"start"] && [camera.state isEqual:@"ready"]) {
        if (![camera start:device height:height]) {
            [camera close];
            return @{@"error":@"unavailable"};
        }
        return @{@"state":@"waiting"};
    }
    if ([camera.state isEqual:@"live"]) {
        if ([op isEqual:@"poll"]) return [camera preview];
        if ([op isEqual:@"freeze"]) return [camera snapshot:serial];
        if ([op isEqual:@"heartbeat"]) return @{@"state":@"live"};
    }
    [camera close];
    return closed();
}

char *enamel_camera(const char *operation,const char *key,const char *identity,const char *device,int height,int serial) {
    @autoreleasepool {
        if (@available(macOS 10.15,*)) {
            NSString *op=[NSString stringWithUTF8String:operation], *nonce=[NSString stringWithUTF8String:key];
            NSString *owner=[NSString stringWithUTF8String:identity], *choice=[NSString stringWithUTF8String:device];
            if (!op || !nonce || !owner || !choice) return NULL;
            __block NSDictionary *value=nil;
            dispatch_sync(cameraQueue(), ^{
                @autoreleasepool {
                    @try {
                        value=step(op,nonce,owner,choice,height,serial);
                    } @catch(NSException *error) {
                        [activeCamera close];
                        value=closed();
                    }
                }
            });
            NSData *data=[NSJSONSerialization dataWithJSONObject:value options:0 error:nil];
            if (!data || data.length>10*1024*1024) return NULL;
            char *out=malloc(data.length+1);
            if (!out) return NULL;
            memcpy(out,data.bytes,data.length);
            out[data.length]=0;
            return out;
        }
        return NULL;
    }
}
void enamel_camera_free(char *reply){ free(reply); }
void enamel_camera_interrupt(void){
    if (@available(macOS 10.15,*)) {
        dispatch_async(cameraQueue(), ^{ [activeCamera close]; });
    }
}
