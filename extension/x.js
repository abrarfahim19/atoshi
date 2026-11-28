// Atoshi's X adapter: what the user actually sees and does on x.com, for the
// X Mirror. Reads only what is on screen; touches no network traffic. Post
// text goes to the local Atoshi app to pick a Topic and is never stored.
(() => {
  // One versioned table of X's own data-testid hooks; X renames them now and then.
  const SELECTORS = {
    version: "2026-11",
    post: 'article[data-testid="tweet"]',
    text: '[data-testid="tweetText"]',
    user: '[data-testid="User-Name"]',
    photo: '[data-testid="tweetPhoto"]',
    video: '[data-testid="videoPlayer"], video',
    card: '[data-testid="card.wrapper"]',
  };
  const ACTIONS = {
    like: "like",
    reply: "reply",
    retweetConfirm: "repost",
    repostConfirm: "repost",
    bookmark: "bookmark",
    share: "share",
  };
  const MENU_ACTIONS = [
    [/not interested/i, "not_interested"],
    [/^mute/i, "mute"],
    [/^block/i, "block"],
    [/^report/i, "report"],
  ];
  const BATCH_SIZE = 40;

  const posts = new Map(); // article element -> state
  let menuPost = null; // the post whose ⋯ menu is open
  let degradedSent = false;

  function format(article) {
    if (article.querySelector(SELECTORS.video)) return "video";
    if (article.querySelector(SELECTORS.photo)) return "image";
    if (article.querySelectorAll(SELECTORS.user).length > 1) return "quote";
    if (article.querySelector(SELECTORS.card)) return "link";
    return "text";
  }

  function state(article) {
    let post = posts.get(article);
    if (!post) {
      const author = article.querySelector(SELECTORS.user)?.textContent?.match(/@(\w{1,15})/)?.[1] ?? null;
      post = { author, format: format(article), visibleSince: null, visibleMs: 0, viewable: false, actions: new Set() };
      posts.set(article, post);
    }
    return post;
  }

  function closeInterval(post, now) {
    if (post.visibleSince === null) return;
    const span = now - post.visibleSince;
    post.visibleMs += span;
    if (span >= (post.format === "video" ? 2000 : 1000)) post.viewable = true;
    post.visibleSince = null;
  }

  // Viewable: at least half the post on screen for one continuous second (two for video).
  const visibility = new IntersectionObserver(
    (entries) => {
      const now = performance.now();
      for (const entry of entries) {
        const post = state(entry.target);
        if (entry.intersectionRatio >= 0.5 && document.visibilityState === "visible") {
          post.visibleSince ??= now;
        } else {
          closeInterval(post, now);
        }
      }
      let viewable = 0;
      for (const post of posts.values()) if (post.viewable) viewable++;
      if (viewable >= BATCH_SIZE) flush();
    },
    { threshold: [0, 0.5] },
  );

  function watchNewPosts() {
    for (const article of document.querySelectorAll(SELECTORS.post)) {
      if (!posts.has(article)) {
        state(article);
        visibility.observe(article);
      }
    }
    if (!degradedSent && location.pathname === "/home" && posts.size === 0 && performance.now() > 10_000) {
      degradedSent = true;
      chrome.runtime.sendMessage({ type: "x_degraded", selectors: SELECTORS.version }).catch(() => {});
    }
  }

  let scanQueued = false;
  new MutationObserver(() => {
    if (scanQueued) return;
    scanQueued = true;
    requestAnimationFrame(() => {
      scanQueued = false;
      watchNewPosts();
    });
  }).observe(document.body, { childList: true, subtree: true });
  watchNewPosts();

  // One capture-phase listener for the user's actions on posts.
  document.addEventListener(
    "click",
    (event) => {
      const target = event.target instanceof Element ? event.target : null;
      const hook = target?.closest("[data-testid]")?.getAttribute("data-testid") ?? "";
      const article = target?.closest(SELECTORS.post);
      if (hook === "caret" && article) menuPost = state(article);
      if (hook.endsWith("-follow") && article) state(article).actions.add("follow");
      if (ACTIONS[hook] && article) state(article).actions.add(ACTIONS[hook]);
      if (hook === "retweetConfirm" || hook === "repostConfirm") lastVisible()?.actions.add("repost");
      const menuItem = target?.closest('[role="menuitem"]');
      if (menuItem && menuPost) {
        const label = menuItem.textContent?.trim() ?? "";
        for (const [pattern, action] of MENU_ACTIONS) if (pattern.test(label)) menuPost.actions.add(action);
      }
    },
    true,
  );

  // The repost confirm button sits in a menu outside the post; credit the post in view.
  function lastVisible() {
    let found = null;
    for (const post of posts.values()) if (post.visibleSince !== null) found = post;
    return found;
  }

  function surface() {
    const path = location.pathname;
    if (path === "/home") {
      const tab = document.querySelector('[role="tab"][aria-selected="true"]')?.textContent?.trim();
      return tab === "Following" ? "following" : "for_you";
    }
    if (path.startsWith("/search")) return "search";
    if (/\/status\/\d+/.test(path)) return "post";
    if (path.startsWith("/i/") || path === "/notifications" || path === "/explore") return "other";
    return "profile";
  }

  function flush() {
    const now = performance.now();
    const batch = [];
    for (const [article, post] of posts) {
      closeInterval(post, now);
      if (post.visibleMs > 0 || post.actions.size > 0) {
        batch.push({
          author: post.author,
          format: post.format,
          text: (article.querySelector(SELECTORS.text)?.textContent ?? "").slice(0, 500),
          visible_ms: Math.round(post.visibleMs),
          viewable: post.viewable,
          actions: [...post.actions],
        });
      }
      post.visibleMs = 0;
      post.viewable = false;
      post.actions.clear();
      if (!article.isConnected) {
        visibility.unobserve(article);
        posts.delete(article);
      } else if (document.visibilityState === "visible") {
        post.visibleSince = null;
      }
    }
    if (batch.length) {
      chrome.runtime
        .sendMessage({ type: "x_batch", surface: surface(), selectors: SELECTORS.version, posts: batch })
        .catch(() => {});
    }
  }

  addEventListener("pagehide", flush);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") flush();
  });
  chrome.runtime.onMessage.addListener((message) => {
    if (message?.type === "x_flush") flush();
  });
})();
