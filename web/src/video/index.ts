// Videos larger than 720p sent as 720p, where pictures go smaller (media.ts): the work is
// done in a worker of its own (worker.ts), one for each video, gone when it is done.

import type { Answer, Ask } from "./worker";

/**
 * The video as an MP4 file of at most 720p (H.264, and its sound), where it is larger than that
 * or in HEVC, and the browser can make one; nothing where it goes as it is.
 */
export async function smallerVideo(file: File): Promise<File | undefined> {
  const worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  try {
    const answer = await new Promise<Answer>((resolve) => {
      worker.onmessage = ({ data }: MessageEvent<Answer>) => resolve(data);
      worker.onerror = (event) => resolve({ not: event.message || "the worker stopped" });
      worker.postMessage({ file } satisfies Ask);
    });
    if ("not" in answer) {
      console.info(`${file.name} goes as it is:`, answer.not);
      return undefined;
    }
    return new File([answer.made], `${file.name.replace(/\.[^./]+$/, "") || "video"}.mp4`, { type: "video/mp4" });
  } finally {
    worker.terminate();
  }
}

/** Whether this browser can make a video 720p: whether it has an H.264 encoder (WebCodecs). */
export async function canMakeVideosSmaller(): Promise<boolean> {
  if (typeof VideoEncoder === "undefined" || typeof VideoDecoder === "undefined") return false;
  const support = await VideoEncoder.isConfigSupported({ codec: "avc1.42e01f", width: 1280, height: 720, bitrate: 2_500_000 }).catch(() => undefined);
  return support?.supported === true;
}
