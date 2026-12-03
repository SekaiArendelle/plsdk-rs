# HTTP API client

## Scope (files + line ranges read)
- `D:\projects\physicslab\physicslab\web\api.py:1-2005`
- `D:\projects\physicslab\physicslab\web\_request.py:1-157`
- `D:\projects\physicslab\physicslab\web\_threadpool.py:1-187`
- `D:\projects\physicslab\physicslab\web\webutils.py:1-757`
- `D:\projects\physicslab\physicslab\publish.py:1-188`
- `D:\projects\physicslab\physicslab\errors.py:1-114`
- `D:\projects\physicslab\physicslab\constant.py:1-18` (storage paths only; no API host/port definitions)

## Reference data (tables, exact literals)

### Authentication and `User`
All four accept `domain="physics-api-cn.turtlesim.com"` by default and POST HTTPS port `443` to `Users/Authenticate` except preference login, which delegates to token login. Version is the three Quantum-Physics version parts concatenated as an integer, or `2411` if unavailable. Device `Language` is `Chinese`; its fixed `Identifier` is `<redacted>`.

| Entry point | Headers / body | Result |
|---|---|---|
| `anonymous_login` | `Content-Type: application/json`; `Login: null`, `Password: null`, `Version`, `Device` | Checks response and builds `User`; no token/auth headers on request. |
| `email_login(email, password)` | Same header; `Login: email`, `Password: password`, `Version`, `Device` | Same `User` mapping. |
| `token_login(token, auth_code)` | JSON header plus `x-API-Token`, `x-API-AuthCode`; body has null `Login`/`Password`, `Version`, `Device` | Same `User` mapping; response values replace the input credentials in stored state. |
| `preference_login(path, region="China")` | Reads cached credentials with `quantum_physics.get_cached_login(path, region)`, then calls `token_login` | Requires `pathlib.Path`; source documents missing file / damaged, unbound or invalid cached account errors. |

Successful authentication reads top-level `Token`, `AuthCode`, and `Data`; from `Data.User`: `IsBinded`, `ID`, `Nickname`, `Signature`, `Gold`, `Level`, `Avatar`, `AvatarRegion`, `Decoration`, `Verification`; also `Data.DeviceToken` and `Data.Statistic`. `User` stores those as `token`, `auth_code`, `is_binded`, `user_id`, `nickname`, `signature`, `gold`, `level`, `avatar`, `avatar_region`, `decoration`, `verification`, `device_token`, `statistic`, plus `domain`. `token` / `device_token` / nickname / signature may be `None`; account binding is represented by `is_binded`.

### Shared transport and response contract
- API base: `https://{domain}:443/{path}`; default API domain above. `get_start_page` hardcodes that domain. Static media uses `physics-static-cn.turtlesim.com`; image upload uses `http://v0.api.upyun.com/qphysics`.
- `_request` exposes HTTP/HTTPS GET and POST; API JSON operations use HTTPS POST. Dict bodies become UTF-8 `json.dumps`; response JSON is returned as a dict. POST decompresses only when `Content-Encoding == "gzip"`.
- No explicit timeout or retry is set in `_request`; `urlopen` transport/HTTP errors propagate. HTTPS verification defaults on. `get_avatar(usehttps=True)` uses `requests.get(..., verify=False)`; HTTP is default. Neither avatar request specifies a timeout.
- JSON API success is exactly `Status == 200`. `_check_response_json` otherwise raises `errors.ResponseFail(response["code"], ... response["Message"])`. `ResponseFail` retains `err_code` / `err_msg`. HTTP errors are separate from this API-level status.
- `_check_response` (not called in `api.py`) first calls `requests.Response.raise_for_status`; its non-200 path calls `response_json()` although `response_json` is a dict (apparent bug). `get_summary` defines 403/404 callback behavior but does not pass the callback; apparent dead code.
- `_serialize_token(None)` sends the literal string `"null"` in authenticated API headers; it is not an absent header.
- `webutils._run_task`: `max_retry=0` means one attempt; `n>0` allows `n+1` attempts; `None` retries indefinitely. Retries catch `TimeoutError`, listed `urllib3` connection errors, and `requests.exceptions.HTTPError`; after finite exhaustion it raises `errors.MaxRetryError("max retry reached")`. Core `_request` uses `urllib`, so its `urllib.error.HTTPError` is not the listed requests exception: effective retry coverage is not uniform.
- `async_*` API methods use `asyncio.to_thread` around blocking calls; `User` itself is blocking. Iterators use custom `_threadpool.ThreadPool`: bounded workers, `SimpleQueue`, daemon threads, task result/exception propagation and pending-task cancellation. `webutils` defaults to 4 workers; notification iteration queues up to 2500 tasks. This is not an async HTTP transport.

### Endpoint inventory
Authenticated `User` JSON calls below use HTTPS port `443`, headers `Content-Type: application/json`, `x-API-Token`, `x-API-AuthCode`; each returns the API response dict via `_check_response_json`. Each has a matching `async_<method>` wrapper unless noted. `{domain}` is the `User.domain` set at login.

| Area / method | Route and payload | Notes / response |
|---|---|---|
| Public start page `get_start_page()` | GET `https://physics-api-cn.turtlesim.com:443/Users` | JSON-decoded, then `_check_response_json`; module-level async wrapper. |
| Media `get_avatar(id,index,category,size,usehttps=False)` | GET `http(s)://physics-static-cn.turtlesim.com:{80|443}/{users/avatars\|experiments/images}/{id[0:4]}/{id[4:6]}/{id[6:8]}/{id[8:]}/{index}.jpg!{size}` | `category`: `users` or `experiments`; size: `small.round`, `thumbnail`, `full`. Returns bytes; body containing `<Error>` raises `IndexError("avatar not found")`. |
| Library `get_library()` | `Contents/GetLibrary`; `{Identifier:"Discussions", Language:"Chinese"}` | Returns API dict. |
| Experiments `query_experiments(...)` | `Contents/QueryExperiments`; `Query` fields: `Category` (`.value`), `Languages`, `ExcludeLanguages`, `Tags`, `ExcludeTags`, `ModelTags:null`, `ModelID:null`, `ParentID:null`, `UserID`, `Special:null`, `From`, `Skip`, `Take`, `Days:0`, `Sort:0`, `ShowAnnouncement:false` | Null tag lists remain null; absent language lists become `[]`; tags serialize `.value`. Returns API dict. |
| Experiments `get_summary(id,category)` | `Contents/GetSummary`; `{ContentID, Category:.value}` | Returns API dict. |
| Experiments `get_derivatives(id,category)` | `Contents/GetDerivatives`; `{ContentID, Category:.value}` | Returns API dict. |
| Experiments `get_experiment(content_id,category=None)` | `Contents/GetExperiment`; `{ContentID}` | If category supplied, first calls `get_summary` and uses `Data.ContentID`; then returns API dict. |
| Experiments `confirm_experiment(summary_id,category,image_counter)` | `Contents/ConfirmExperiment`; `{SummaryID, Category:.value, Image, Extension:".jpg"}` | Low-level publish confirmation; returns API dict. |
| Experiments `remove_experiment(id,category,reason=None)` | `Contents/RemoveExperiment`; `{Category:.value, SummaryID, Hiding:true, Reason}`; adds `x-API-Version` (version digits or `"2411"`) | Hides/removes content; mutating. |
| Comments `get_comments(id,type,take=16,skip=0,comment_id=None)` | `Messages/GetComments`; `{TargetID, TargetType, CommentID, Take, Skip}` | `skip` is timestamp in milliseconds per doc; returns API dict. |
| Comments `post_comment(id,type,content,reply_id=None,special=None)` | `Messages/PostComment`; `{TargetID, TargetType, Language:"Chinese", ReplyID, Content, Special}` | `reply_id` defaults to `""`; supported target types `User`, `Discussion`, `Experiment`; special is `null` or `"Reminder"`. May look up a reply nickname from recognized localized reply prefixes. Mutating. |
| Comments `remove_comment(comment_id,type)` | `Messages/RemoveComment`; `{TargetType, CommentID}` | Deletes a comment; mutating. |
| Users `get_user_by_name(name)` / `get_user_by_id(id)` | `Users/GetUser`; respectively `{Name}` / `{ID}` | Dict response. `get_user(msg, GetUserMode)` dispatches by ID/name; compatibility wrapper. |
| Users `get_profile()` | `Contents/GetProfile`; `{ID: self.user_id}` | Dict response. |
| Messages `get_message(id)` | `Messages/GetMessage`; `{MessageID}` | Doc says reads system email; whether it marks a message read is UNVERIFIED. |
| Messages `get_messages(category_id,skip=0,take=16,no_templates=True)` | `Messages/GetMessages`; `{CategoryID, Skip, Take, NoTemplates}` | Category IDs: `0..5` (all, system email, follows/fans, comments/replies, work notifications, management records). |
| Content support `get_supporters(id,category,skip=0,take=16)` | `Contents/GetSupporters`; `{ContentID, Category:.value, Skip, Take}` | Dict response. |
| Relations `get_relations(user_id,display_type="Follower",skip=0,take=20,query="")` | `Users/GetRelations`; `{UserID, DisplayType, Skip, Take, Query}` | `Follower` maps to `0`, `Following` to `1`. |
| Relations `follow(target_id,action=True)` | `Users/Follow`; `{TargetID, Action:int(action)}` | Follow/unfollow; mutating. |
| Profile `rename(nickname)` | `Users/Rename`; `{Target:nickname, UserID:self.user_id}` | Mutating. |
| Profile `modify_information(target)` | `Users/ModifyInformation`; `{Target, Field:"Signature"}` | Changes signature; mutating. |
| Rewards `receive_bonus(activity_id,index)` | `Users/ReceiveBonus`; `{ActivityID, Index, Statistic:self.statistic}` | Claims a daily reward; mutating. |
| Moderation `ban(id,reason,length)` | `Users/Ban`; `{TargetID, Reason, Length}` | Length must be positive days; privileged mutation. |
| Moderation `unban(id,reason)` | `Users/Unban`; `{TargetID, Reason}` | Privileged mutation. |
| Image upload `upload_image(policy,authorization,path)` | Multipart POST `http://v0.api.upyun.com/qphysics`; fields `policy`, `authorization`, `file` (filename `temp.jpg`) | `requests`; response HTTP checked, then JSON `code == 200`; returns JSON dict, otherwise `ResponseFail`. Upload credentials come from submit response `Data.Token.Policy` / `Authorization`. |
| Publish `upload_experiment(expe,user,category,image_path)` | `Contents/SubmitExperiment`; JSON compressed with gzip; headers `x-API-Token`, `x-API-AuthCode`, `x-API-Version`, `Accept-Encoding:gzip`, `Content-Type:gzipped/json`; body `{Summary, Workspace}` plus optional `Request:{FileSize, Extension:".jpg"}` | `Summary` gets author profile/version; `Workspace.Summary=null`. Image `FileSize` is negated at `>=1048576` (code comment says backend bug workaround). Submit response dict; then confirm, then optional image upload. Multi-step mutation. |
| Publish `update_experiment(expe,user,image_path=None)` | Same `Contents/SubmitExperiment` | Requires existing experiment ID; optional image upload; does not call confirmation in this function. Multi-step mutation. |

## Cross-cutting patterns
- API endpoint names are path literals with case-sensitive JSON field names; category/tag values come from enum `.value` (enum definitions were not in requested read set; concrete values UNVERIFIED).
- Reads are often POSTs. Treat semantics, not verb, as safety signal. Read-oriented inventory: start page, avatar, library, experiment query/detail/summary/derivatives, user/profile lookup, comments/messages listing, supporters, relations. `get_message` read side effect is UNVERIFIED.
- State-changing calls: `confirm_experiment`, `remove_experiment`, `post_comment`, `remove_comment`, `star_content`, image upload, follow, rename, signature change, reward claim, ban/unban, experiment submit/update. `star_content`: `Type` `0` favorite, `1` support with gold; `Status:false` unfavorites only type 0, support has no corresponding reversal in this method.
- `publish.upload_experiment` and `update_experiment` can partially complete: submit occurs before confirm/upload; no rollback is implemented. For shared-account testing, stick to reads and avoid auth/write flows unless using an isolated account and disposable content. Do not retry mutations blindly: source shows no idempotency key.
- Iterators are convenience pagers over these calls: comments use pages of 20; notification/experiment/relations request `take=-101` (backend behavior assumed by source); ban/warning iterators filter fetched messages locally. Iterator retry/concurrency is separate from the API transport.

## Gotchas
- `get_start_page` uses fixed host; authenticated calls use `User.domain`. Media and image upload use different hosts/protocols.
- HTTPS verification is deliberately disabled for HTTPS avatar fetches only; a safer Rust default is certificate verification, not global replication of this exception.
- Network timeout is unspecified throughout the inspected transport. Error behavior differs across `urllib`, `requests`, transport exceptions, HTTP status, and JSON `Status`.
- `_check_response` is unused and apparently broken on API errors; `get_summary`'s custom 403/404 callback is not wired in. Verify actual server error schemas before translating.
- Submit/update are not one atomic operation; tests can leave submitted content or orphan image state after later-stage failure.

## Rust design implications
- Provide a synchronous client with one configured, pooled HTTP transport; make connect/read/overall timeouts explicit, retain TLS verification, and separate API, static-image, and upload hosts.
- Centralize exact path, method, header, JSON casing, gzip and multipart handling. Decode `Content-Encoding` robustly; gzip request bytes only for submit calls. Preserve `"null"` token behavior where required.
- Model request inputs and confirmed response fields as typed structs/enums; keep unknown nested `Data` payloads losslessly flexible until schemas are verified. Distinguish transport, HTTP, JSON decode, API `Status`, and domain errors; do not reproduce the unused callback bug.
- Expose mutation intent clearly and avoid automatic retries for writes absent verified idempotency. Label dangerous actions; require explicit calls for comments, profile/relation changes, rewards, moderation, and publication. Keep shared-account integration tests read-only or use isolated accounts.
- Do not port `asyncio.to_thread` or the custom spin-polling pool into a synchronous design. If bulk iterators are needed, use bounded workers, cancellation-safe task ownership, ordered results only where required, and explicit retry policy.
- Keep credentials in secret-aware types/config, never logs or debug output; avoid implicit preference-file credential extraction unless specifically requested by the application.
