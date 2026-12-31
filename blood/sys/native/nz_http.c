#include <curl/curl.h>
#include <errno.h>
#include <netdb.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>

#include "nz_bytes.h"

typedef struct {
  uint8_t *data;
  size_t len, cap;
} buffer;

typedef struct {
  CURLM *multi;
  CURL *easy;
  struct curl_slist *headers, *pins;
  buffer head, body;
  size_t body_at;
  int headed, done;
  CURLcode result;
  char error[CURL_ERROR_SIZE];
} nz_http;

typedef struct {
  uint64_t sent;
  uint64_t held;
  int32_t connected;
  int32_t headed;
  int32_t done;
  int32_t result;
  int32_t os_error;
  int32_t status;
} nz_http_state;

static int append(buffer *b, const void *data, size_t len) {
  if (b->len + len > b->cap) {
    size_t cap = (b->len + len) * 2;
    uint8_t *more = realloc(b->data, cap);
    if (!more) return 0;
    b->data = more;
    b->cap = cap;
  }
  memcpy(b->data + b->len, data, len);
  b->len += len;
  return 1;
}

static size_t on_body(char *data, size_t size, size_t n, void *user) {
  nz_http *h = user;
  return append(&h->body, data, size * n) ? size * n : 0;
}

/* The lines of the last head; what follows its empty line are trailers. */
static size_t on_head(char *line, size_t size, size_t n, void *user) {
  nz_http *h = user;
  size_t len = size * n;
  if (h->headed) return len;
  if (len > 5 && !memcmp(line, "HTTP/", 5)) h->head.len = 0;
  if (!append(&h->head, line, len)) return 0;
  long status = 0;
  curl_easy_getinfo(h->easy, CURLINFO_RESPONSE_CODE, &status);
  if (status >= 200 && (line[0] == '\r' || line[0] == '\n')) h->headed = 1;
  return len;
}

static pthread_once_t once = PTHREAD_ONCE_INIT;
static void start_curl(void) { curl_global_init(CURL_GLOBAL_DEFAULT); }

static struct curl_slist *lines(const char *text) {
  struct curl_slist *all = NULL;
  while (*text) {
    size_t n = strcspn(text, "\n");
    char *line = strndup(text, n);
    if (line) all = curl_slist_append(all, line);
    free(line);
    text += n + (text[n] == '\n');
  }
  return all;
}

int32_t nz_http_close(nz_http *h) {
  if (h->multi && h->easy) curl_multi_remove_handle(h->multi, h->easy);
  curl_easy_cleanup(h->easy);
  curl_multi_cleanup(h->multi);
  curl_slist_free_all(h->headers);
  curl_slist_free_all(h->pins);
  free(h->head.data);
  free(h->body.data);
  free(h);
  return 0;
}

/* headers, pins: one in each line. proxy: "" for none. form: 0 only a head comes back, 1 no body goes out, 2 it does. */
nz_http *nz_http_open(const char *method, const char *url, const char *headers, const char *pins, const char *proxy,
                      const uint8_t *body, size_t body_len, int32_t form) {
  pthread_once(&once, start_curl);
  nz_http *h = calloc(1, sizeof *h);
  if (!h) return NULL;
  h->easy = curl_easy_init();
  h->multi = curl_multi_init();
  if (!h->easy || !h->multi) {
    nz_http_close(h);
    return NULL;
  }
  h->headers = lines(headers);
  h->pins = lines(pins);
  CURL *e = h->easy;
  curl_easy_setopt(e, CURLOPT_URL, url);
  curl_easy_setopt(e, CURLOPT_NOSIGNAL, 1L);
  curl_easy_setopt(e, CURLOPT_QUICK_EXIT, 1L);
  curl_easy_setopt(e, CURLOPT_PROTOCOLS_STR, "http,https");
  curl_easy_setopt(e, CURLOPT_HTTP_VERSION, CURL_HTTP_VERSION_1_1);
  curl_easy_setopt(e, CURLOPT_ACCEPT_ENCODING, "gzip");
  curl_easy_setopt(e, CURLOPT_CONNECTTIMEOUT_MS, 86400000L);
  curl_easy_setopt(e, CURLOPT_PROXY, proxy);
  curl_easy_setopt(e, CURLOPT_NOPROXY, "");
  curl_easy_setopt(e, CURLOPT_SUPPRESS_CONNECT_HEADERS, 1L);
  curl_easy_setopt(e, CURLOPT_HTTPHEADER, h->headers);
  curl_easy_setopt(e, CURLOPT_RESOLVE, h->pins);
  curl_easy_setopt(e, CURLOPT_WRITEFUNCTION, on_body);
  curl_easy_setopt(e, CURLOPT_WRITEDATA, h);
  curl_easy_setopt(e, CURLOPT_HEADERFUNCTION, on_head);
  curl_easy_setopt(e, CURLOPT_HEADERDATA, h);
  curl_easy_setopt(e, CURLOPT_ERRORBUFFER, h->error);
  if (form == 0) curl_easy_setopt(e, CURLOPT_NOBODY, 1L);
  if (form == 2) {
    curl_easy_setopt(e, CURLOPT_POST, 1L);
    curl_easy_setopt(e, CURLOPT_POSTFIELDSIZE_LARGE, (curl_off_t)body_len);
    curl_easy_setopt(e, CURLOPT_COPYPOSTFIELDS, body_len ? (const char *)body : "");
  }
  curl_easy_setopt(e, CURLOPT_CUSTOMREQUEST, method);
  curl_multi_add_handle(h->multi, e);
  return h;
}

static void run(nz_http *h) {
  int running = 0, left = 0;
  CURLMsg *message;
  curl_multi_perform(h->multi, &running);
  while ((message = curl_multi_info_read(h->multi, &left)))
    if (message->msg == CURLMSG_DONE) {
      h->done = 1;
      h->result = message->data.result;
    }
}

static nz_http_state state_of(nz_http *h) {
  curl_off_t sent = 0, connected = 0;
  long os_error = 0, status = 0;
  curl_easy_getinfo(h->easy, CURLINFO_SIZE_UPLOAD_T, &sent);
  curl_easy_getinfo(h->easy, CURLINFO_PRETRANSFER_TIME_T, &connected);
  curl_easy_getinfo(h->easy, CURLINFO_OS_ERRNO, &os_error);
  curl_easy_getinfo(h->easy, CURLINFO_RESPONSE_CODE, &status);
  return (nz_http_state){
      .sent = (uint64_t)sent,
      .held = h->body.len - h->body_at,
      .connected = connected > 0,
      .headed = h->headed,
      .done = h->done,
      .result = (int32_t)h->result,
      .os_error = (int32_t)os_error,
      .status = (int32_t)status,
  };
}

/* Goes on with the transfer, waiting at most wait_ms for the network when that changes nothing yet. */
void nz_http_step(nz_http *h, int32_t wait_ms, nz_http_state *state) {
  nz_http_state before = state_of(h);
  if (!h->done) run(h);
  *state = state_of(h);
  if (state->done || wait_ms <= 0 || state->held || state->headed != before.headed ||
      state->connected != before.connected || state->sent != before.sent)
    return;
  curl_multi_poll(h->multi, NULL, 0, wait_ms, NULL);
  run(h);
  *state = state_of(h);
}

/* What of the body is held, moved out. Its length. */
uint64_t nz_http_take(nz_http *h, uint8_t *out, size_t cap) {
  size_t n = h->body.len - h->body_at;
  if (n > cap) n = cap;
  if (n) memcpy(out, h->body.data + h->body_at, n);
  h->body_at += n;
  if (h->body_at == h->body.len) h->body_at = h->body.len = 0;
  return n;
}

nz_bytes *nz_http_head(nz_http *h) { return nz_bytes_of(h->head.data, h->head.len); }

nz_bytes *nz_http_error(nz_http *h) {
  const char *text = h->error[0] ? h->error : curl_easy_strerror(h->result);
  return nz_bytes_of(text, strlen(text));
}

nz_bytes *nz_http_os_message(int32_t os_error) {
  char text[256];
  return strerror_r(os_error, text, sizeof text) ? NULL : nz_bytes_of(text, strlen(text));
}

/* The address relative leads to from base ("" for none), or a part of it. which: 0 all, 1 scheme, 2 host, 3 port. */
nz_bytes *nz_http_url(const char *base, const char *relative, int32_t which) {
  CURLU *u = curl_url();
  char *text = NULL;
  const CURLUPart parts[] = {CURLUPART_URL, CURLUPART_SCHEME, CURLUPART_HOST, CURLUPART_PORT};
  CURLUcode bad = *base ? curl_url_set(u, CURLUPART_URL, base, CURLU_NON_SUPPORT_SCHEME) : CURLUE_OK;
  if (!bad) bad = curl_url_set(u, CURLUPART_URL, relative, CURLU_NON_SUPPORT_SCHEME);
  if (!bad) bad = curl_url_get(u, parts[which], &text, which == 3 ? CURLU_DEFAULT_PORT : 0);
  nz_bytes *part = bad ? NULL : nz_bytes_of(text, strlen(text));
  curl_free(text);
  curl_url_cleanup(u);
  return part;
}

typedef struct {
  pthread_mutex_t lock;
  pthread_cond_t changed;
  int users, done, result;
  buffer addresses;
  char host[];
} nz_lookup;

static void let_go(nz_lookup *l) {
  pthread_mutex_lock(&l->lock);
  int left = --l->users;
  pthread_mutex_unlock(&l->lock);
  if (left) return;
  pthread_cond_destroy(&l->changed);
  pthread_mutex_destroy(&l->lock);
  free(l->addresses.data);
  free(l);
}

static void *look_up(void *user) {
  nz_lookup *l = user;
  struct addrinfo hints = {.ai_family = AF_UNSPEC, .ai_socktype = SOCK_STREAM}, *found = NULL;
  int result = getaddrinfo(l->host, NULL, &hints, &found);
  buffer all = {0};
  for (struct addrinfo *a = found; a && !result; a = a->ai_next) {
    char text[NI_MAXHOST];
    if (!getnameinfo(a->ai_addr, a->ai_addrlen, text, sizeof text, NULL, 0, NI_NUMERICHOST)) {
      append(&all, text, strlen(text));
      append(&all, "\n", 1);
    }
  }
  if (found) freeaddrinfo(found);
  pthread_mutex_lock(&l->lock);
  l->addresses = all;
  l->result = result;
  l->done = 1;
  pthread_cond_signal(&l->changed);
  pthread_mutex_unlock(&l->lock);
  let_go(l);
  return NULL;
}

/* Looks a host up on a thread of its own, which nobody has to wait for. */
nz_lookup *nz_lookup_start(const char *host) {
  size_t len = strlen(host);
  nz_lookup *l = calloc(1, sizeof *l + len + 1);
  if (!l) return NULL;
  memcpy(l->host, host, len);
  pthread_mutex_init(&l->lock, NULL);
  pthread_cond_init(&l->changed, NULL);
  l->users = 2;
  pthread_t thread;
  if (pthread_create(&thread, NULL, look_up, l)) {
    l->users = 1;
    let_go(l);
    return NULL;
  }
  pthread_detach(thread);
  return l;
}

/* INT32_MIN while it goes on, then 0 or what getaddrinfo said. */
int32_t nz_lookup_wait(nz_lookup *l, int32_t wait_ms) {
  struct timespec until;
  clock_gettime(CLOCK_REALTIME, &until);
  until.tv_sec += wait_ms / 1000;
  until.tv_nsec += (long)(wait_ms % 1000) * 1000000;
  if (until.tv_nsec >= 1000000000) {
    until.tv_sec++;
    until.tv_nsec -= 1000000000;
  }
  pthread_mutex_lock(&l->lock);
  while (!l->done && pthread_cond_timedwait(&l->changed, &l->lock, &until) != ETIMEDOUT) {}
  int32_t result = l->done ? l->result : INT32_MIN;
  pthread_mutex_unlock(&l->lock);
  return result;
}

/* The addresses it found, one in each line, and the end of the lookup. */
nz_bytes *nz_lookup_close(nz_lookup *l) {
  pthread_mutex_lock(&l->lock);
  nz_bytes *found = nz_bytes_of(l->addresses.data, l->addresses.len);
  pthread_mutex_unlock(&l->lock);
  let_go(l);
  return found;
}
