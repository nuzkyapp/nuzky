#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include "shell.h"

static NSPasteboard *board_of(const uint8_t *name, size_t len) {
  if (!len) return NSPasteboard.generalPasteboard;
  return [NSPasteboard pasteboardWithName:[[NSString alloc] initWithBytes:name length:len encoding:NSUTF8StringEncoding]];
}

static uint64_t give(NSData *data, uint8_t *out, size_t room) {
  if (data.length && data.length <= room) memcpy(out, data.bytes, data.length);
  return data.length;
}

/* A file that may hold a picture or a video: one of a kind the system does not know may too. */
static bool may_show(NSURL *url) {
  UTType *type = [UTType typeWithFilenameExtension:url.pathExtension];
  return !type || type.dynamic || [type conformsToType:UTTypeImage] || [type conformsToType:UTTypeMovie];
}

static NSArray<NSURL *> *files_of(NSPasteboard *board) {
  return [board readObjectsForClasses:@[ NSURL.class ] options:@{NSPasteboardURLReadingFileURLsOnlyKey : @YES}];
}

/* The pictures and videos among the files on the clipboard called `name`, or the person's own without one; each path ends with
   a zero. Answers how many bytes there are, which fill `out` when they fit. */
uint64_t nz_shell_clipboard_files(const uint8_t *name, size_t len, uint8_t *out, size_t room) {
  @autoreleasepool {
    NSMutableData *all = [NSMutableData data];
    for (NSURL *url in files_of(board_of(name, len))) {
      const char *path = may_show(url) ? url.filePathURL.path.UTF8String : NULL;
      if (path) [all appendBytes:path length:strlen(path) + 1];
    }
    return give(all, out, room);
  }
}

/* The picture on the clipboard as a PNG, in the same way; none where files or text were copied, as programs put a picture of
   the text beside it. */
uint64_t nz_shell_clipboard_picture(const uint8_t *name, size_t len, uint8_t *out, size_t room) {
  @autoreleasepool {
    NSPasteboard *board = board_of(name, len);
    if (files_of(board).count || [board availableTypeFromArray:@[ NSPasteboardTypeString ]]) return 0;
    NSData *png = [board dataForType:NSPasteboardTypePNG];
    if (!png) {
      NSData *tiff = [[NSImage alloc] initWithPasteboard:board].TIFFRepresentation;
      png = tiff ? [[NSBitmapImageRep imageRepWithData:tiff] representationUsingType:NSBitmapImageFileTypePNG properties:@{}] : nil;
    }
    return give(png, out, room);
  }
}
