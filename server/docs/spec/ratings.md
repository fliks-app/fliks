# Spec: a user's own ratings

Scope: what a user thinks of a title, on any kind of media. The ratings of the metadata providers are `media.rating` (`metadata.md`) and have nothing to do with these. The web client shows nothing of them yet; Subsonic clients (`opensubsonic.md` rule 25) and plugins (`plugins.md` rule 85) read and write them.

## Storage

1. Table `user_ratings` (`1789000001570_user-ratings.sql`), one row per user and target: a media (`groupId` and `itemId` null), a group (a season) or an item (an episode, a track, an issue), never both. `rating` is 1 to 10, `ratedAt` when the user gave it, `source` null for a rating made here and else what wrote it (`plugin:<id>`). Deleting the user or the target deletes the row.
2. A cleared rating keeps its row with `rating` null, so a sync carries the removal and does not bring the old value back. Every reader but that sync takes it as unrated.
3. `rev`, the primary key, takes a new value from its sequence on every change: it is the cursor of `ratings-list`.
4. An item a user rated is not dropped by a refresh that stops listing it. When two books merge, the ratings of the absorbed one move; of two ratings of the whole work by one user, the newest stays.

## Rules

5. The user's own write always applies, at the current instant. A write with a `source` applies only over an older `ratedAt`, so the newest wins; an instant to come is taken as now. Clearing what is not rated changes nothing.
6. Ratings are private: no route, card or profile shows them to another user, admins included.

## Routes

| Route | Answer |
|---|---|
| `GET /api/ratings/:mediaId` | 200, the caller's ratings in the media `[{groupId, itemId, rating, ratedAt}]`, the media's own first; empty when none |
| `PUT /api/ratings` | 200 with no body; body `{mediaId, groupId?, itemId?, rating}`, unknown keys 400; `rating` null or absent clears |

7. Both take an `Authed` caller (401, then 403). `PUT` answers 400 for a `rating` that is not a whole number from 1 to 10 and for both `groupId` and `itemId`, 404 `Media|Season|Episode #<id> not found` for a target that is missing, hidden from the caller or not in the media (`social.md` rule 48).
