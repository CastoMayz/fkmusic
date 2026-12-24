#import <Cocoa/Cocoa.h>
#import <MediaPlayer/MediaPlayer.h>
#import <stdbool.h>
#import <stdint.h>
#import <string.h>

void fkmusic_place_settings(void *viewPtr) {
    NSView *view = (__bridge NSView *)viewPtr;
    NSWindow *window = view.window;
    NSScreen *screen = NSScreen.mainScreen ?: window.screen;
    if (!window || !screen) return;

    // Include the title bar and leave room for the menu bar and Dock.
    NSRect area = screen.visibleFrame;
    NSRect frame = window.frame;
    frame.size.width = MIN(frame.size.width, NSWidth(area));
    frame.size.height = MIN(frame.size.height, NSHeight(area));
    frame.origin.x = NSMidX(area) - NSWidth(frame) / 2;
    frame.origin.y = NSMidY(area) - NSHeight(frame) / 2;
    [window setFrame:frame display:YES];
}

typedef void (*fkmusic_media_callback_t)(int32_t action, double value);

static fkmusic_media_callback_t g_media_callback = NULL;
static id g_play_target = nil;
static id g_pause_target = nil;
static id g_toggle_target = nil;
static id g_stop_target = nil;
static id g_prev_target = nil;
static id g_next_target = nil;
static id g_seek_target = nil;

static void fkmusic_register_simple_command(MPRemoteCommand *command, id __strong *slot, int32_t action) {
    if (*slot) {
        [command removeTarget:*slot];
        *slot = nil;
    }
    *slot = [command addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
        if (g_media_callback) {
            g_media_callback(action, 0.0);
        }
        return MPRemoteCommandHandlerStatusSuccess;
    }];
}

void fkmusic_start_macos_media(fkmusic_media_callback_t callback) {
    void (^setup)(void) = ^{
        @autoreleasepool {
            g_media_callback = callback;
            MPRemoteCommandCenter *commandCenter = [MPRemoteCommandCenter sharedCommandCenter];
            fkmusic_register_simple_command(commandCenter.playCommand, &g_play_target, 1);
            fkmusic_register_simple_command(commandCenter.pauseCommand, &g_pause_target, 2);
            fkmusic_register_simple_command(commandCenter.togglePlayPauseCommand, &g_toggle_target, 3);
            fkmusic_register_simple_command(commandCenter.stopCommand, &g_stop_target, 4);
            fkmusic_register_simple_command(commandCenter.previousTrackCommand, &g_prev_target, 5);
            fkmusic_register_simple_command(commandCenter.nextTrackCommand, &g_next_target, 6);

            if (g_seek_target) {
                [commandCenter.changePlaybackPositionCommand removeTarget:g_seek_target];
                g_seek_target = nil;
            }
            g_seek_target = [commandCenter.changePlaybackPositionCommand
                addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
                    if (g_media_callback
                        && [event isKindOfClass:[MPChangePlaybackPositionCommandEvent class]]) {
                        MPChangePlaybackPositionCommandEvent *seekEvent =
                            (MPChangePlaybackPositionCommandEvent *)event;
                        g_media_callback(7, seekEvent.positionTime);
                    }
                    return MPRemoteCommandHandlerStatusSuccess;
                }];
        }
    };

    if ([NSThread isMainThread]) {
        setup();
    } else {
        dispatch_async(dispatch_get_main_queue(), setup);
    }
}

void fkmusic_update_macos_media(
    int32_t status,
    bool can_play,
    bool can_pause,
    bool can_prev,
    bool can_next,
    bool can_seek,
    double position_secs,
    double duration_secs,
    const char *title,
    const char *artist,
    const char *album
) {
    NSString *nsTitle = (title && title[0] != '\0') ? [NSString stringWithUTF8String:title] : nil;
    NSString *nsArtist = (artist && artist[0] != '\0') ? [NSString stringWithUTF8String:artist] : nil;
    NSString *nsAlbum = (album && album[0] != '\0') ? [NSString stringWithUTF8String:album] : nil;

    void (^applyUpdate)(void) = ^{
        @autoreleasepool {
            MPRemoteCommandCenter *commandCenter = [MPRemoteCommandCenter sharedCommandCenter];
            commandCenter.playCommand.enabled = can_play;
            commandCenter.pauseCommand.enabled = can_pause;
            commandCenter.togglePlayPauseCommand.enabled = (can_play || can_pause);
            commandCenter.stopCommand.enabled = (status != 0);
            commandCenter.previousTrackCommand.enabled = can_prev;
            commandCenter.nextTrackCommand.enabled = can_next;
            commandCenter.changePlaybackPositionCommand.enabled = can_seek;

            MPNowPlayingInfoCenter *center = [MPNowPlayingInfoCenter defaultCenter];
            if (@available(macOS 10.12.2, *)) {
                if (status == 2) {
                    center.playbackState = MPNowPlayingPlaybackStatePlaying;
                } else if (status == 1) {
                    center.playbackState = MPNowPlayingPlaybackStatePaused;
                } else {
                    center.playbackState = MPNowPlayingPlaybackStateStopped;
                }
            }

            if (!nsTitle) {
                center.nowPlayingInfo = nil;
                return;
            }

            NSMutableDictionary *info = [NSMutableDictionary dictionary];
            info[MPMediaItemPropertyTitle] = nsTitle;
            if (nsArtist) {
                info[MPMediaItemPropertyArtist] = nsArtist;
            }
            if (nsAlbum) {
                info[MPMediaItemPropertyAlbumTitle] = nsAlbum;
            }
            if (duration_secs > 0.0) {
                info[MPMediaItemPropertyPlaybackDuration] = @(duration_secs);
            }
            info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = @(position_secs);
            info[MPNowPlayingInfoPropertyPlaybackRate] = (status == 2) ? @1.0 : @0.0;
            center.nowPlayingInfo = info;
        }
    };

    if ([NSThread isMainThread]) {
        applyUpdate();
    } else {
        dispatch_async(dispatch_get_main_queue(), applyUpdate);
    }
}

void fkmusic_set_macos_app_icon(const uint8_t *rgba, uint32_t width, uint32_t height) {
    if (!rgba || width == 0 || height == 0) {
        return;
    }
    NSUInteger bytesPerRow = (NSUInteger)width * 4;
    NSUInteger totalBytes = bytesPerRow * (NSUInteger)height;
    NSData *pixelData = [NSData dataWithBytes:rgba length:totalBytes];

    void (^applyIcon)(void) = ^{
        @autoreleasepool {
            NSBitmapImageRep *rep = [[NSBitmapImageRep alloc]
                initWithBitmapDataPlanes:NULL
                              pixelsWide:(NSInteger)width
                              pixelsHigh:(NSInteger)height
                           bitsPerSample:8
                         samplesPerPixel:4
                                hasAlpha:YES
                                isPlanar:NO
                          colorSpaceName:NSCalibratedRGBColorSpace
                             bytesPerRow:(NSInteger)bytesPerRow
                            bitsPerPixel:32];
            if (!rep || !rep.bitmapData) {
                return;
            }
            memcpy(rep.bitmapData, pixelData.bytes, totalBytes);
            NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize((CGFloat)width, (CGFloat)height)];
            [image addRepresentation:rep];
            [NSApplication sharedApplication].applicationIconImage = image;
        }
    };

    if ([NSThread isMainThread]) {
        applyIcon();
    } else {
        dispatch_async(dispatch_get_main_queue(), applyIcon);
    }
}
