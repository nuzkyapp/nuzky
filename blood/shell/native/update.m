#import <Foundation/Foundation.h>
#include <arpa/inet.h>
#include <errno.h>
#include <stdio.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

/* What is used of OpenSSL 3, whose headers the vendored library comes without. */
typedef struct evp_md_st EVP_MD;
typedef struct evp_pkey_st EVP_PKEY;
typedef struct evp_md_ctx_st EVP_MD_CTX;
const EVP_MD *EVP_blake2b512(void);
int EVP_Digest(const void *data, size_t count, unsigned char *md, unsigned int *size, const EVP_MD *type, void *engine);
EVP_PKEY *EVP_PKEY_new_raw_public_key(int type, void *engine, const unsigned char *key, size_t len);
void EVP_PKEY_free(EVP_PKEY *key);
EVP_MD_CTX *EVP_MD_CTX_new(void);
void EVP_MD_CTX_free(EVP_MD_CTX *context);
int EVP_DigestVerifyInit(EVP_MD_CTX *context, void **key_context, const EVP_MD *type, void *engine, EVP_PKEY *key);
int EVP_DigestVerify(EVP_MD_CTX *context, const unsigned char *signature, size_t signature_len, const unsigned char *text, size_t text_len);
enum { ED25519 = 1087 };

/* BLAKE2b of 64 bytes. */
bool nz_shell_blake2b(const uint8_t *data, size_t len, uint8_t *out, size_t room) {
  return room == 64 && EVP_Digest(data, len, out, NULL, EVP_blake2b512(), NULL) == 1;
}

/* Whether the Ed25519 key of 32 bytes made `signature` of `text`. */
bool nz_shell_signed(const uint8_t *key, size_t key_len, const uint8_t *text, size_t text_len, const uint8_t *signature, size_t signature_len) {
  if (key_len != 32 || signature_len != 64) return false;
  EVP_PKEY *public_key = EVP_PKEY_new_raw_public_key(ED25519, NULL, key, key_len);
  EVP_MD_CTX *context = EVP_MD_CTX_new();
  bool good = public_key && context && EVP_DigestVerifyInit(context, NULL, NULL, NULL, public_key) == 1 &&
              EVP_DigestVerify(context, signature, signature_len, text, text_len) == 1;
  EVP_MD_CTX_free(context);
  EVP_PKEY_free(public_key);
  return good;
}

/* Puts each of two folders in the place of the other in one step. 0, or the number of the error. */
int32_t nz_shell_swap(const uint8_t *one, size_t one_len, const uint8_t *other, size_t other_len) {
  @autoreleasepool {
    NSString *a = [[NSString alloc] initWithBytes:one length:one_len encoding:NSUTF8StringEncoding];
    NSString *b = [[NSString alloc] initWithBytes:other length:other_len encoding:NSUTF8StringEncoding];
    if (!a || !b) return EINVAL;
    return renamex_np(a.fileSystemRepresentation, b.fileSystemRepresentation, RENAME_SWAP) ? errno : 0;
  }
}

/* Runs an AppleScript on the main thread, where macOS wants it, so that a question for the password names Nuzky. Answers -1 when
   it ran, else the length of what went wrong, in `why`. */
int64_t nz_shell_run_script(const uint8_t *source, size_t len, uint8_t *why, size_t room) {
  @autoreleasepool {
    NSString *text = [[NSString alloc] initWithBytes:source length:len encoding:NSUTF8StringEncoding];
    __block NSString *failed = nil;
    void (^run)(void) = ^{
      NSDictionary *error = nil;
      if (![[[NSAppleScript alloc] initWithSource:text] executeAndReturnError:&error]) failed = error[NSAppleScriptErrorMessage] ?: @"the script failed";
    };
    if (NSThread.isMainThread) run();
    else dispatch_sync(dispatch_get_main_queue(), run);
    if (!failed) return -1;
    const char *said = failed.UTF8String;
    size_t n = strlen(said) < room ? strlen(said) : room;
    memcpy(why, said, n);
    return (int64_t)n;
  }
}

/* The IPv4 address this computer has in the network its default route goes through, 0 without one. Connecting a UDP socket sends
   nothing. */
uint32_t nz_shell_local_address(void) {
  int s = socket(AF_INET, SOCK_DGRAM, 0);
  if (s < 0) return 0;
  struct sockaddr_in there = {.sin_len = sizeof there, .sin_family = AF_INET, .sin_port = htons(9)}, here = {0};
  inet_pton(AF_INET, "192.0.2.1", &there.sin_addr);
  socklen_t size = sizeof here;
  bool known = !connect(s, (struct sockaddr *)&there, sizeof there) && !getsockname(s, (struct sockaddr *)&here, &size);
  close(s);
  return known ? ntohl(here.sin_addr.s_addr) : 0;
}

/* How long reading from a socket and writing to it wait at most. */
void nz_shell_socket_patience(int32_t fd, int32_t read_s, int32_t write_s) {
  struct timeval reading = {.tv_sec = read_s}, writing = {.tv_sec = write_s};
  setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &reading, sizeof reading);
  setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &writing, sizeof writing);
}
