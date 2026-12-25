# Custom emoji and stickers

**Pack pictures are not encrypted**, even in an encrypted room. The server
can see the pictures you put into a pack of emoji or stickers, your own or
a room's. Smaltino says so before you choose a picture.

## Import custom emoji from a ZIP

In a room where you can edit emoji packs, open the emoji picker beside the
message box. Choose **Add emoji → Import ZIP**. Pick a ZIP containing pictures
you have permission to share, such as a collection from Slack. You need the
actual image files. A list of links or emoji names alone won't work.

Check the pictures, their names and the number of skipped files. Edit the
pack name if you like. You can cancel here without uploading any pictures.

Choose **Import** to make a new pack for everyone in the room.
After import, open the emoji picker or type a name such as `:party-cat:`.
On Android 9 and later, animated GIFs play in the picker, messages and
reactions. Existing packs work after updating the app. Older Android
versions show a still frame.

## If Import ZIP is missing on the web

Open **Add emoji** with the **+** beside the emoji search field. Wait for
Smaltino to check this room's permissions. If the check fails, choose **Try
again**. If the room requires a higher permission level to manage emoji packs
(`m.room.image_pack`), ask someone with that permission to import the ZIP.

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
