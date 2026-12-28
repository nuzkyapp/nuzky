#import <AppKit/AppKit.h>

#include "shell.h"

static NSString *text_of(const uint8_t *bytes, size_t len) {
  return [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding];
}

/* Moves a file to the system's Trash; the reason it could not goes to `why`. Answers its length, 0 once it is there. */
uint64_t nz_shell_trash(const uint8_t *path, size_t len, uint8_t *why, size_t room) {
  @autoreleasepool {
    NSString *text = text_of(path, len);
    NSError *error = nil;
    if (text && [NSFileManager.defaultManager trashItemAtURL:[NSURL fileURLWithPath:text] resultingItemURL:nil error:&error]) return 0;
    const char *said = (error.localizedDescription ?: @"the path is not text").UTF8String;
    size_t n = strlen(said) < room ? strlen(said) : room;
    memcpy(why, said, n);
    return n;
  }
}

/* Opens a file, a folder or a web address with the program the system has for it. */
int32_t nz_shell_open(const uint8_t *what, size_t len, bool address) {
  @autoreleasepool {
    NSString *text = text_of(what, len);
    if (!text) return 0;
    NSURL *url = address ? [NSURL URLWithString:text] : [NSURL fileURLWithPath:text];
    return url && [NSWorkspace.sharedWorkspace openURL:url];
  }
}

/* Shows a file in the Finder. */
int32_t nz_shell_reveal(const uint8_t *path, size_t len) {
  @autoreleasepool {
    NSString *text = text_of(path, len);
    if (!text || ![NSFileManager.defaultManager fileExistsAtPath:text]) return 0;
    [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[ [NSURL fileURLWithPath:text] ]];
    return 1;
  }
}

static NSRunningApplication *app_of(int32_t pid) { return [NSRunningApplication runningApplicationWithProcessIdentifier:pid]; }

/* Brings another running program to the front. */
bool nz_shell_bring_forward(int32_t pid) {
  @autoreleasepool {
    return [app_of(pid) activateWithOptions:NSApplicationActivateAllWindows];
  }
}

/* Has a running app open a file, as the Finder does. */
bool nz_shell_hand_over(int32_t pid, const uint8_t *path, size_t len) {
  @autoreleasepool {
    NSURL *app = app_of(pid).bundleURL;
    NSString *text = text_of(path, len);
    if (!app || !text) return false;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    __block bool opened = false;
    [NSWorkspace.sharedWorkspace openURLs:@[ [NSURL fileURLWithPath:text] ]
                     withApplicationAtURL:app
                            configuration:[NSWorkspaceOpenConfiguration configuration]
                        completionHandler:^(NSRunningApplication *running, NSError *error) {
                          opened = running && !error;
                          dispatch_semaphore_signal(done);
                        }];
    dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC));
    return opened;
  }
}

/* The folder of the files that came with the program; outside an app's folder the one the program is in. */
uint64_t nz_shell_resources(uint8_t *out, size_t room) {
  @autoreleasepool {
    const char *path = NSBundle.mainBundle.resourcePath.UTF8String;
    size_t n = path ? strlen(path) : 0;
    if (n > room) return 0;
    memcpy(out, path, n);
    return n;
  }
}

/* Before any other thread exists, so that no program the app starts inherits it. */
void nz_shell_forget_variable(const uint8_t *name, size_t len) {
  @autoreleasepool {
    unsetenv(text_of(name, len).UTF8String);
  }
}

/* The arguments the program was started with, without its own name, each ended by a zero: Blood knows only those of its own
   programs, not those of a library. Answers how many bytes they take, also when there is less room. */
uint64_t nz_shell_arguments(uint8_t *out, size_t room) {
  @autoreleasepool {
    NSMutableData *all = [NSMutableData new];
    NSArray<NSString *> *given = NSProcessInfo.processInfo.arguments;
    for (NSUInteger i = 1; i < given.count; i++) [all appendBytes:given[i].UTF8String length:strlen(given[i].UTF8String) + 1];
    if (all.length <= room) memcpy(out, all.bytes, all.length);
    return all.length;
  }
}

/* The commit the app was built from, which `scripts/blood-app.sh` notes in it; nothing outside an app's folder. */
uint64_t nz_shell_commit(uint8_t *out, size_t room) {
  @autoreleasepool {
    NSString *commit = [NSBundle.mainBundle objectForInfoDictionaryKey:@"NuzkyCommit"];
    size_t n = commit ? strlen(commit.UTF8String) : 0;
    if (n > room) return 0;
    memcpy(out, commit.UTF8String, n);
    return n;
  }
}
