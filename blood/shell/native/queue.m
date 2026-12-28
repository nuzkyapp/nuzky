#import <Foundation/Foundation.h>
#include <pthread.h>
#include <string.h>
#include <unistd.h>

#include "shell.h"

@interface NzSaid : NSObject
@property int32_t kind;
@property double x, y;
@property int64_t number;
@property(copy) NSArray<NSString *> *texts;
@end
@implementation NzSaid
@end

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static NSMutableArray<NzSaid *> *waiting;
static int wake_end = -1;

void nz_shell_listen(int32_t end) {
  pthread_mutex_lock(&lock);
  wake_end = end;
  if (!waiting) waiting = [NSMutableArray new];
  pthread_mutex_unlock(&lock);
}

static void ring(void) {
  if (wake_end >= 0) (void)!write(wake_end, "", 1);
}

void nz_shell_say(int32_t kind, double x, double y, int64_t number, NSArray<NSString *> *texts) {
  if (!kind) {
    ring();
    return;
  }
  NzSaid *said = [NzSaid new];
  said.kind = kind;
  said.x = x;
  said.y = y;
  said.number = number;
  said.texts = texts ?: @[];
  pthread_mutex_lock(&lock);
  if (kind == NZ_FILES_OVER && waiting.lastObject.kind == NZ_FILES_OVER) [waiting removeLastObject];
  [waiting addObject:said];
  pthread_mutex_unlock(&lock);
  ring();
}

/* The kind of the oldest thing said, 0 when nothing waits; its texts, each ended by a zero, take `*length` bytes. */
int32_t nz_shell_said(double *x, double *y, int64_t *number, uint64_t *length) {
  pthread_mutex_lock(&lock);
  NzSaid *first = waiting.firstObject;
  if (first) {
    *x = first.x;
    *y = first.y;
    *number = first.number;
    *length = 0;
    for (NSString *text in first.texts) *length += strlen(text.UTF8String) + 1;
  }
  pthread_mutex_unlock(&lock);
  return first.kind;
}

/* Copies the texts of the oldest one out and lets it go. */
void nz_shell_take(uint8_t *out, size_t length) {
  pthread_mutex_lock(&lock);
  size_t at = 0;
  for (NSString *text in waiting.firstObject.texts) {
    size_t n = strlen(text.UTF8String) + 1;
    if (at + n > length) break;
    memcpy(out + at, text.UTF8String, n);
    at += n;
  }
  if (waiting.count) [waiting removeObjectAtIndex:0];
  pthread_mutex_unlock(&lock);
}
