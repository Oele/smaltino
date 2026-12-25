# Custom emoji and stickers

**Pack pictures are not encrypted**, even in an encrypted room. The server
can see the pictures you put into a pack of emoji or stickers, your own or
a room's. Smaltino says so before you choose a picture.

## Import custom emoji

In a room where you can edit emoji packs, open the emoji picker beside the
message box and choose **Add emoji**. Only share pictures you have permission
to use.

- Choose **Import pictures** to select one or more files together. For example,
  choose `blue cup.png` and `blue_cup.gif` to preview `:blue_cup:` and
  `:blue_cup_2:` if both names are available. The file names supply the
  suggestions. You can select up to 2,048 files totalling 16 MiB, with up to
  1,000 usable pictures. Each can be a PNG, GIF, JPEG or WebP up to 1 MiB
  and 1,024 pixels on each side.
- Choose **Import folder** to include pictures in a folder and its
  subfolders. Smaltino looks for PNG, GIF, JPEG and WebP files, skips
  hidden names and sorts pictures by relative path. The same picture and
  size limits apply. Keep the folder to 2,048 entries or fewer, including
  subfolders and other files. On the web, this option appears when the
  browser supports choosing a folder.
  For example, `a/cup.png` and `b/cup.png` become `:cup:` and `:cup_2:`
  if those names are free. Smaltino leaves folder names out of the pack.
  Check the preview carefully if the folder contains other pictures.
  To include just a few files, choose **Import pictures**.
- To paste pictures, copy the images themselves. Links alone won't work.
  On the web, open **Import pictures** and choose **Paste pictures**.
  If a paste field appears, use your keyboard or the browser's Paste
  command there. On Android and iOS, choose **Paste pictures** in
  **Add emoji**. The same picture and size limits apply. Smaltino
  reads the pictures only when you paste. Check the preview before
  sharing them with the room. If any pictures are missing, save them
  as files and choose **Import pictures**.
- Choose **Import ZIP** to open an archive of pictures, such as a collection
  from Slack. You need the actual image files. A list of links or emoji names
  alone won't work.

Check the pictures, their names and the number of skipped files. Edit the
pack name if you like. You can cancel here without uploading any pictures.

Choose **Import** to make a new pack for everyone in the room.
After import, open the emoji picker or type a name such as `:party-cat:`.
On Android 9 and later, animated GIFs play in the picker, messages and
reactions. Existing packs work after updating the app. Older Android
versions show a still frame.

## If the import buttons are missing on the web

Open **Add emoji** with the **+** beside the emoji search field. Wait for
Smaltino to check this room's permissions. If the check fails, choose **Try
again**. If the room requires a higher permission level to manage emoji packs
(`m.room.image_pack`), ask someone with that permission to import the pictures.

To use a pack yourself in another room, open **Room info → Emoji and stickers**
in its original room and turn on **Use in every room** for that pack. This keeps
one copy of the pack and adds it to your picker across rooms.

## Preparing the archive

- Put PNG, GIF, JPEG or WebP images anywhere in the ZIP, including inside
  subfolders. Animated GIFs keep their animation. Smaltino skips hidden files,
  unsupported formats and unreadable images.
- Use pictures up to 1 MiB and 1024 pixels on each side. The ZIP can be up to
  16 MiB and contain up to 1,000 emoji in at most 2,048 entries. If you hit the
  size limits, split the collection into smaller ZIPs. The reader also bounds
  decompressed data and total pixels.
- The file name becomes the emoji name. For example, `Party Cat.gif` becomes
  `:Party_Cat:`. Smaltino adds `_2`, `_3` and so on for names already in use.
  The preview shows the names that will be imported.
- A large collection may appear as several numbered packs to fit the server's
  message size limit. If the connection drops during import, check which packs
  appeared before trying again. Reimporting the same files creates new emoji.
