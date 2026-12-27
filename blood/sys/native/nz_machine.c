#include <CommonCrypto/CommonDigest.h>
#include <CoreFoundation/CoreFoundation.h>
#include <Security/Security.h>
#include <errno.h>
#include <libproc.h>
#include <pwd.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/resource.h>
#include <sys/statvfs.h>
#include <sys/sysctl.h>
#include <unistd.h>

#include "nz_bytes.h"

/* The first of the languages the person prefers. */
nz_bytes *nz_machine_locale(void) {
  CFArrayRef all = CFLocaleCopyPreferredLanguages();
  nz_bytes *first = NULL;
  char text[256];
  if (all && CFArrayGetCount(all) &&
      CFStringGetCString(CFArrayGetValueAtIndex(all, 0), text, sizeof text, kCFStringEncodingUTF8))
    first = nz_bytes_of(text, strlen(text));
  if (all) CFRelease(all);
  return first;
}

int64_t nz_machine_footprint(int32_t pid) {
  struct rusage_info_v4 info;
  return proc_pid_rusage(pid, RUSAGE_INFO_V4, (rusage_info_t *)&info) ? -1 : (int64_t)info.ri_phys_footprint;
}

int32_t nz_machine_threads(void) { return (int32_t)sysconf(_SC_NPROCESSORS_ONLN); }

uint64_t nz_machine_memory(void) {
  uint64_t bytes = 0;
  size_t size = sizeof bytes;
  return sysctlbyname("hw.memsize", &bytes, &size, NULL, 0) ? 0 : bytes;
}

/* The file a path leads to, each name written as it is on the disk. */
nz_bytes *nz_machine_real_path(const char *path) {
  char *real = realpath(path, NULL);
  nz_bytes *held = real ? nz_bytes_of(real, strlen(real)) : NULL;
  free(real);
  return held;
}

int64_t nz_machine_free_bytes(const char *path) {
  struct statvfs about;
  return statvfs(path, &about) ? -1 : (int64_t)((uint64_t)about.f_bavail * about.f_frsize);
}

int32_t nz_machine_read_only(const char *path) {
  struct statfs about;
  return statfs(path, &about) ? -1 : (about.f_flags & MNT_RDONLY) != 0;
}

/* The path of an existing file as the disk writes it, without links. NULL with the reason in `error`. */
nz_bytes *nz_machine_real_path(const char *path, int32_t *error) {
  char *real = realpath(path, NULL);
  *error = real ? 0 : errno;
  if (!real) return NULL;
  nz_bytes *out = nz_bytes_of(real, strlen(real));
  free(real);
  return out;
}

/* The home folder the system has for the person. */
nz_bytes *nz_machine_home(void) {
  char text[4096];
  struct passwd entry, *found = NULL;
  if (getpwuid_r(getuid(), &entry, text, sizeof text, &found) || !found || !found->pw_dir) return NULL;
  return nz_bytes_of(found->pw_dir, strlen(found->pw_dir));
}

int32_t nz_machine_group(int32_t pid) { return getpgid(pid); }

int32_t nz_machine_parent(void) { return getppid(); }

int32_t nz_machine_kill(int32_t pid, int32_t signal) { return kill(pid, signal); }

void nz_machine_ignore(int32_t which) { signal(which, SIG_IGN); }

CC_SHA256_CTX *nz_digest_new(void) {
  CC_SHA256_CTX *c = malloc(sizeof *c);
  if (c) CC_SHA256_Init(c);
  return c;
}

void nz_digest_update(CC_SHA256_CTX *c, const uint8_t *bytes, size_t len) {
  while (len) {
    CC_LONG n = len > 1u << 30 ? 1u << 30 : (CC_LONG)len;
    CC_SHA256_Update(c, bytes, n);
    bytes += n;
    len -= n;
  }
}

void nz_digest_finish(CC_SHA256_CTX *c, uint8_t *out) {
  CC_SHA256_Final(out, c);
  free(c);
}

/* key: RSAPublicKey of PKCS#1 in DER. */
int32_t nz_machine_verify_rs256(const uint8_t *key, size_t key_len, const uint8_t *text, size_t text_len,
                                const uint8_t *signature, size_t signature_len) {
  const void *names[] = {kSecAttrKeyType, kSecAttrKeyClass};
  const void *values[] = {kSecAttrKeyTypeRSA, kSecAttrKeyClassPublic};
  CFDictionaryRef about =
      CFDictionaryCreate(NULL, names, values, 2, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  CFDataRef k = CFDataCreate(NULL, key, (CFIndex)key_len);
  CFDataRef t = CFDataCreate(NULL, text, (CFIndex)text_len);
  CFDataRef s = CFDataCreate(NULL, signature, (CFIndex)signature_len);
  SecKeyRef public = SecKeyCreateWithData(k, about, NULL);
  int32_t good =
      public && SecKeyVerifySignature(public, kSecKeyAlgorithmRSASignatureMessagePKCS1v15SHA256, t, s, NULL);
  if (public) CFRelease(public);
  CFRelease(about);
  CFRelease(k);
  CFRelease(t);
  CFRelease(s);
  return good;
}
