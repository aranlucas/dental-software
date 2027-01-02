// Generated samples only. All entry points that could ask for permission,
// enumerate hardware or start a capture session are excluded from these tests.
#import "camera.m"
#import <assert.h>

static CIImage *sample(CGFloat red,CGFloat blue) {
    CIColor *color=[CIColor colorWithRed:red green:0.1 blue:blue alpha:1];
    return [[CIImage imageWithColor:color] imageByCroppingToRect:CGRectMake(0,0,96,64)];
}
static void expectFrame(NSString *encoded,BOOL red,BOOL jpeg){
    NSData *data=[[NSData alloc] initWithBase64EncodedString:encoded options:0];
    assert(data.length>10);
    const unsigned char *b=data.bytes;
    assert(b[0]==(jpeg?0xff:0x89));
    NSBitmapImageRep *rgb=[NSBitmapImageRep imageRepWithData:data];
    assert(rgb.pixelsWide==96 && rgb.pixelsHigh==64);
    NSColor *color=[[rgb colorAtX:2 y:1] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    assert(red ? color.redComponent>color.blueComponent : color.blueComponent>color.redComponent);
}
API_AVAILABLE(macos(10.15))
static EnamelCamera *fake(void){
    EnamelCamera *c=[EnamelCamera new];
    activeCamera=c;
    c.nonce=@"camera-one";c.owner=@"staff-A";c.state=@"live";
    c.heartbeat=c.created=c.lastFrame=ticks();
    return c;
}
static NSDictionary *reply(const char *operation,const char *key,const char *owner,int serial){
    char *text=enamel_camera(operation,key,owner,"",720,serial);
    assert(text);
    NSData *data=[NSData dataWithBytes:text length:strlen(text)];
    enamel_camera_free(text);
    return [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
}
int main(void){
    @autoreleasepool{
      if (@available(macOS 10.15,*)){
        EnamelCamera *c=fake();
        assert([reply("poll","camera-one","staff-A",0)[@"state"] isEqual:@"waiting"]);
        c.latest=sample(1,0);
        NSDictionary *a=reply("poll","camera-one","staff-A",0);
        expectFrame(a[@"jpeg"],YES,YES);
        c.latest=sample(0,1);
        NSDictionary *b=reply("poll","camera-one","staff-A",0);
        expectFrame(b[@"jpeg"],NO,YES);
        assert([a[@"serial"] intValue]==1&&[b[@"serial"] intValue]==2);
        expectFrame(reply("freeze","camera-one","staff-A",1)[@"png"],YES,NO);
        expectFrame(reply("freeze","camera-one","staff-A",2)[@"png"],NO,NO);
        assert([reply("freeze","camera-one","staff-A",7)[@"error"] isEqual:@"changed"]);
        c.latest=sample(1,0);
        assert([reply("poll","camera-one","staff-A",0)[@"serial"] intValue]==3);
        assert([reply("freeze","camera-one","staff-A",1)[@"error"] isEqual:@"changed"]);
        expectFrame(reply("freeze","camera-one","staff-A",2)[@"png"],NO,NO);
        CIColor *blue=[CIColor colorWithRed:0.1 green:0.1 blue:0.9 alpha:1];
        c.latest=[[CIImage imageWithColor:blue] imageByCroppingToRect:CGRectMake(0,0,1920,1080)];
        NSDictionary *preview=reply("poll","camera-one","staff-A",0);
        assert([preview[@"serial"] intValue]==4);
        NSBitmapImageRep *small=[NSBitmapImageRep imageRepWithData:[[NSData alloc] initWithBase64EncodedString:preview[@"jpeg"] options:0]];
        assert(small.pixelsWide==720 && small.pixelsHigh==405);
        NSDictionary *still=reply("freeze","camera-one","staff-A",4);
        NSBitmapImageRep *full=[NSBitmapImageRep imageRepWithData:[[NSData alloc] initWithBase64EncodedString:still[@"png"] options:0]];
        assert(full.pixelsWide>1600 && full.pixelsWide*full.pixelsHigh<=1600000);
        assert([still[@"width"] intValue]==1920 && [still[@"height"] intValue]==1080);
        assert([reply("heartbeat","camera-one","staff-A",0)[@"state"] isEqual:@"live"]);
        assert([reply("poll","other","staff-A",0)[@"state"] isEqual:@"closed"]);
        assert([reply("cancel","other","",0)[@"state"] isEqual:@"closed"]);
        assert(!c.ended);
        assert([reply("poll","camera-one","staff-B",0)[@"state"] isEqual:@"closed"]);
        assert(c.ended && !c.latest && !c.previous && !c.shown);
        c=fake();c.lastFrame=ticks()-7;
        assert([reply("heartbeat","camera-one","staff-A",0)[@"state"] isEqual:@"closed"]);
        c=fake();c.heartbeat=ticks()-8;
        assert([reply("poll","camera-one","staff-A",0)[@"state"] isEqual:@"closed"]);
        c=fake();c.state=@"permission";
        assert([reply("poll","camera-one","staff-A",0)[@"state"] isEqual:@"permission"]);
        enamel_camera_interrupt();
        assert([reply("poll","camera-one","staff-A",0)[@"state"] isEqual:@"closed"]);
        assert(c.ended&&!activeCamera);
        c=fake();c.created=ticks()-310;
        assert([reply("freeze","camera-one","staff-A",1)[@"state"] isEqual:@"closed"]);
      }
    }
    return 0;
}
