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
  and 1,024 pixels on each side, or up to 4 MiB and 2,048 pixels if it moves.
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
  alone won't work. Keep any pack manifest in the ZIP.

Check the pictures, their names and the number of skipped files. Edit the
pack name if you like. You can cancel here without uploading any pictures.

Choose **Import** to make a new pack for everyone in the room.
After import, open the emoji picker or type a name such as `:party-cat:`.
On Android 9 and later, animated GIFs play in the picker, messages and
reactions. Existing packs work after updating the app. Older Android
versions show a still frame.

## Custom emoji as reactions

When you react to a message with a custom emoji from the picker, Smaltino
sends the emoji's name with it, such as `:party-cat:`, so that other apps can
show the name where they can't show the picture. The server can read that
name, as it can read which picture it is, **also in an encrypted room**:
reactions are not encrypted. A name that is no valid shortcode is left out.
Touching a reaction that is there already sends the picture's address only.

## If the import buttons are missing on the web

Open **Add emoji** with the **+** beside the emoji search field. Wait for
Smaltino to check this room's permissions. If the check fails, choose **Try
again**. If the room requires a higher permission level to manage emoji packs
(`m.room.image_pack`), ask someone with that permission to import the pictures.

To use a pack yourself in another room, open **Room info → Emoji and stickers**
in its original room and turn on **Use in every room** for that pack. This keeps
one copy of the pack and adds it to your picker across rooms.

## Make, change and delete a room's packs

If you may change a room's emoji and stickers, **Room info → Emoji and
stickers** has more to it. Others in the room don't see these buttons.

- **New pack** makes a pack without pictures. Give it a name of at most 80
  characters. A picture that stands for the pack, a credit of at most 200
  characters, and what the pack is for (emoji, stickers or both) are optional.
  A room can hold several packs side by side. Only those who may change the
  room's packs see one with nothing in it.
- **Add pictures** puts one or more pictures into a pack, each named after its
  file. If the pack has that name already, the new one gets `_2`, `_3` and so
  on. See [Pictures in a pack](#pictures-in-a-pack) for what they can be.
- **Edit pack** changes the name, picture, credit and use. The pictures in it
  stay. If you change what a pack is for, that goes for all its pictures, also
  for one that another app had marked otherwise.
- **Delete pack**, in the same form, removes the pack for everyone in the room,
  after asking you. Messages that were sent with its pictures keep them, and
  the pictures stay on the server. Matrix can't take a pack out of a room's
  history: an empty entry stays in its place.

A pack's own picture is not encrypted, like the pictures in it. It can be the
same as those, with one difference: a large one is made smaller also if it
moves, and then no longer does.

## Pictures in a pack

Pictures in a pack are not encrypted. Whichever way one comes into a pack, added
by hand, imported or taken from another service, only the picture is uploaded, and
nothing else that its file holds: not where a photo was taken, when and with which
camera, no comments, and no video or second picture behind it. The picture itself
stays as it was, with its colours and all of its frames. Two kinds of files are
different:

- **A photo that its camera marked to be turned** is turned upright and saved
  again, because not every app reads that mark. One that moves keeps the mark, and
  nothing beside it.
- **A file that is damaged** is saved again if Smaltino can still read the picture
  in it. If it can't, or if the picture moves, it is refused, or skipped in an
  import.

Pictures that an older version of Smaltino or another app uploaded stay as they
are on the server. To clean them, remove them from the pack and add them again.

Other people see the pictures of a pack in their own apps. What you add by hand,
an emoji, a sticker or pictures for a room's pack, is therefore uploaded as every
app can show it:

- A PNG, JPEG, GIF or WebP of at most 1 MiB, and 1,024 pixels on each side, is
  uploaded as it is.
- A larger one, up to 16 MiB and 10,000 pixels on a side, is made smaller: at most
  512 pixels on its longer side. It stands upright, and what is see-through in it
  stays so.
- A picture that moves is never made to stand still. It is uploaded as it is, up
  to 4 MB and 2,048 pixels on each side. A larger one is refused.
- A photo in HEIC, as an iPhone makes them, becomes a JPEG. On the web only
  Safari can do that.
- Other kinds, such as SVG, are refused, and Smaltino says which picture it is, by
  the name of its file. An iPhone's photo library gives no names: there it says
  "This picture".

If you choose several pictures at once and one is refused, the others are added
all the same. Smaltino then says how many were added, and why another was not.

## Packs of a space

A space can hold packs too, and they are offered in its rooms. Open **Space
info → Emoji and stickers** to see them, and to make, change and delete them if
you may change the space.

In a room, the packs of its space stand after the room's own, with **From the
space …** under their names. If that space is in a space itself, the packs of
that one follow, and so on, up to five spaces. You get the packs only of spaces
you are in. **Use in every room** works as for a room's pack: you then have it
outside the space as well, for as long as you are in the space.

Which space a room belongs to is what the room itself says, as Matrix has it
(MSC2545, in Matrix since 1.19). A room made in a space says so. A room that
was added to a space later often names none: it then offers the packs of a
space you are in that lists it. If several do, it is the one with the lowest
ID. Other apps may show the packs of the named space only.

The pickers show the emoji and stickers you have in every room first, then the
room's, then those of its spaces. If two have the same name, writing `:name:`
gives the first.

## Share packs, and add packs from a link

A pack belongs to its room, so you share it with the link to that room. On the
page **Emoji and stickers** of a room with packs, choose **Share these packs**.
Someone who gets the link needs to be able to join the room to use its packs.

To add packs from a link, open the emoji picker, choose **Add emoji** and then
**Packs from a link**, and give the link or the address of the room, such as
`#glazes:example.org`. Smaltino shows the room and its packs. Looking adds
nothing and joins nothing. Choose the packs you want; you then have them in
every room.

Packs work only for people in their room. If you are not in it, Smaltino says
that adding its packs joins the room, and that the people there can see that
you are in it. Nothing happens until you choose **Join and add**. Some rooms
show their packs only to people in them, and in a room of more than 5,000
people Smaltino doesn't look before you join. Then you can choose **Join and
show packs** and pick the packs after that. If you leave the room, its packs
are no longer offered to you.

## Emoji of a Mastodon server

In **Add emoji**, choose **From a Mastodon server** and give the server's name,
such as `example.social`. That server sees your network address, and so does the
server where it keeps its pictures, as when you visit its website. They get
nothing else about you: no name, no account and no cookies. Nothing is asked
before you choose **Show emoji**.

You see the emoji in the server's own groups. Search them, and choose some or
all, up to 1,000 at a time. They go with you into every room or, if you may
change this room's packs, into a new pack for everyone in it. The pack names the
server as its credit. Emoji that the server hides from its own picker are left
out. Akkoma, Pleroma and GoToSocial servers that answer the same question work
too.

A picture can be a PNG, GIF, JPEG or WebP up to 1 MiB and 1,024 pixels on each
side. While they come you see how far it is, and you can leave it until the last
picture is there: nothing is added then. You are told how many could not be had
or used. Your own pack holds up to 1,000 pictures. For more, make a pack in a
room and turn on **Use in every room** for it.

In a browser, a server can be asked only if it lets other websites ask. Mastodon
does that for the list, but not every server does it for its pictures. If the
browser gets no answer it may read, Smaltino says so. Then use the app on a
device, or save the pictures and choose **Import pictures** or **Import ZIP**.

## Stickers from Signal

Under the stickers, choose **Stickers from Signal** and give the link to a
sticker pack: `https://signal.art/addstickers/#pack_id=…`. Signal's server sees
your network address and which pack it is, and gets nothing else about you.
Nothing is asked before you choose **Show stickers**.

You see the pack's title, its author and its stickers. Choose **Add** to have
them with you in every room or, if you may change this room's packs, as a new
pack for everyone in it. The author stays named as the pack's credit. Each
sticker is called after its emoji, such as `:coffee:`.

Signal keeps its packs locked, and the link holds the key. Smaltino opens the
pack on your device. The stickers go to your homeserver **unlocked**, as all pack
pictures do.

Others made these emoji and stickers. Add them only if you may use them.

## Where your own emoji and stickers are kept

Your own pack is kept in a private room of your own, the way Matrix describes it,
so that other apps can show your emoji and stickers too. Nobody else is in the
room, and Smaltino shows it nowhere: not among your conversations, not in search,
and not where you share or forward something. In another app you see it as a room
called "My emoji".

- **Nothing to do.** Smaltino makes the room when you first add a picture. If you
  already have a pack, it moves there the next time you add or remove one, and
  the old copy is emptied only after the pictures have been read back from the
  room.
- **Other apps** show the pack if they know Matrix's image packs, under their
  current or their earlier names. An app that shows only packs kept with the
  account, as Smaltino did before, no longer shows it. What another app or an
  older Smaltino adds comes along with your next change. What another app removes
  under the earlier names alone stays in your pack: remove it in Smaltino.
- **Don't leave the room** in another app: the pack goes with it. If you invite
  someone, it becomes a room like any other, with a pack that both of you see.
- **The server can see the pictures**, as before. The room is not encrypted, and
  pack pictures never are.
- If your server or account may not make rooms, the pack stays where it was, kept
  with your account. There it holds about 200 pictures.

## Save a pack as a ZIP

For a room pack, open **Room info → Emoji and stickers** and choose
**Save as ZIP** under the pack you want. Everyone in the room can save its
packs, also without permission to change them. For your own pack, use the
download button beside the pack in the emoji or sticker picker.

The ZIP contains the pictures as they are in the pack, including stickers, and
two files that match emoji names to pictures: `pack.json`, as Pleroma and
Akkoma read it, and `meta.json`, as Misskey reads it. Smaltino opens the ZIP
again with the same names. It is always called `emoji.zip`: neither the room
nor your account is named in it. The pictures are saved without details that
another app or an older Smaltino left in their files, such as where a photo was
taken. Smaltino may adjust names to keep file names unique and usable on
different systems.

A pack is saved whole or not at all. Every picture that Smaltino puts into a pack
fits, also a large one that moves. Saving fails if a picture is missing or
unreadable, if the pack holds more than 1,000 pictures or 16 MiB, or if another app
put a picture into it that is larger than [Smaltino takes](#pictures-in-a-pack).
Smaltino says so if the pack is too large.

## Preparing the archive

- Put PNG, GIF, JPEG or WebP images anywhere in the ZIP, including inside
  subfolders. Animated GIFs keep their animation. Smaltino skips hidden files,
  unsupported formats and unreadable images.
- Use pictures up to 1 MiB and 1024 pixels on each side. One that moves can be up
  to 4 MiB and 2048 pixels. The ZIP can be up to 16 MiB and contain up to 1,000
  emoji in at most 2,048 entries. If you hit the size limits, split the collection
  into smaller ZIPs. The reader also bounds decompressed data and total pixels:
  1,000 stickers of 512 pixels on each side fit.
- If the ZIP has a `pack.json` (Pleroma, Akkoma) or `meta.json` (Misskey) at
  its top level, Smaltino can use a name from that file. For example,
  `images/79fe.png` can appear as `:blue_cup:`. The path must match exactly,
  including any folders.
- If there's no matching name or the two files disagree, the file name becomes
  the emoji name. For example, `Party Cat.gif` becomes `:Party_Cat:`. Smaltino
  adds `_2`, `_3` and so on for names already in use. The preview shows the
  names that will be imported.
- A large collection may appear as several numbered packs to fit the server's
  message size limit. If the connection drops during import, check which packs
  appeared before trying again. Reimporting the same files creates new emoji.
