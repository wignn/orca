import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type SocialPost = {
  event_id?: string;
  post_id?: string;
  platform?: string;
  author_username?: string;
  author_display_name?: string;
  text?: string;
  url?: string;
  created_at?: string;
  media_urls?: unknown;
};

function SocialImage({ url }: { url: string }) {
  const [failed, setFailed] = useState(false);
  if (failed) return null;
  return <a href={url} target="_blank" rel="noopener noreferrer" className="social-media-link" aria-label="Open post image">
    <img src={url} alt="Post attachment" loading="lazy" referrerPolicy="no-referrer" onError={() => setFailed(true)} />
  </a>;
}

export function SocialFeedPanel() {
  const [posts, setPosts] = useState<SocialPost[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const result: any = await invoke("pia_get_social_posts");
        const payload = result?.data ?? result;
        if (payload?.error) throw new Error(String(payload.error));
        if (!Array.isArray(payload?.items)) throw new Error("Invalid social response");
        if (active) {
          setPosts(payload.items.filter((post: SocialPost) => post.platform?.toLowerCase() === "x" || post.platform?.toLowerCase() === "twitter"));
          setError(null);
        }
      } catch (reason) {
        if (active) { setPosts([]); setError(String(reason)); }
      } finally {
        if (active) setLoading(false);
      }
    };
    refresh();
    const timer = setInterval(refresh, 60_000);
    return () => { active = false; clearInterval(timer); };
  }, []);

  return <>
    <div className="ph"><span className="code">X</span>Social<span className="ph-r">X POSTS</span></div>
    <div className="pb scroll social-feed">
      {loading && <div className="empty">Loading social posts.</div>}
      {error && <div className="empty" title={error}>Social feed unavailable: {error}</div>}
      {!loading && !error && !posts.length && <div className="empty">No X posts available.</div>}
      {posts.map((post, index) => {
        const url = post.url && /^https:\/\/(?:www\.)?(?:x\.com|twitter\.com)\//i.test(post.url) ? post.url : null;
        const time = post.created_at && !Number.isNaN(Date.parse(post.created_at)) ? new Date(post.created_at).toLocaleString() : "—";
        const media = Array.isArray(post.media_urls) ? post.media_urls.filter((item): item is string =>
          typeof item === "string" && /^https:\/\//i.test(item)) : [];
        return <article className="social-post" key={post.event_id || post.post_id || index}>
          <div className="social-meta"><strong>{post.author_display_name || post.author_username || "X user"}</strong><span>{post.author_username ? `@${post.author_username}` : ""}</span><time dateTime={post.created_at}>{time}</time></div>
          <p>{post.text || "Post text unavailable"}</p>
          {media.length > 0 && <div className="social-media">{media.map((image, i) => <SocialImage key={`${image}-${i}`} url={image} />)}</div>}
          {url && <a href={url} target="_blank" rel="noopener noreferrer">VIEW ON X ↗</a>}
        </article>;
      })}
    </div>
  </>;
}
