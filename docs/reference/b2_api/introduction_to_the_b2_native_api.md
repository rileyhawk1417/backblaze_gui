---
source: https://www.backblaze.com/apidocs/introduction-to-the-b2-native-api
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div id="doc_main_content" class="main_content_block">

Contents x

- [<span class="article-title"> Welcome to Backblaze B2 API Documentation </span>](introduction-to-api-documentation)
- [<span class="article-title"> S3 Compatible API </span>](introduction-to-the-s3-compatible-api)
- [<span class="article-title"> Partner API </span>](introduction-to-the-partner-api)
- [<span class="article-title"> B2 Native API </span>](introduction-to-the-b2-native-api)
- [<span class="article-title"> Public Organizations API </span>](introduction-to-the-public-organizations-api)
- [<span class="article-title"> Backblaze IAM and STS API </span>](introduction-to-the-iam-sts-api)

------------------------------------------------------------------------

Introduction

- 05 May 2025

<!-- -->

-  Print
-  Dark Light

Contents

# Introduction

- Updated on 05 May 2025

<!-- -->

-  Print
-  Dark Light

------------------------------------------------------------------------

Article summary<span id="close-ai-article-summary" class="close"></span>

Did you find this summary helpful?

Thank you for your feedback

The B2 Native API can be used to access functionality, such as application key management and lifecycle rules.

<div class="section infoBox">

For more information about the B2 Native API and specific how-to guides, click [here](https://backblaze-prod.us.document360.io/docs/cloud-storage-native-api).

</div>

Using the B2 Native API, you can:

- Upload, download, and delete files
- Create and manage the buckets that hold files
- Manage the configuration of your account

## Prerequisites

To get started, you will need to have "B2 Cloud Storage" enabled in your account settings. For detailed instructions, check out the Getting Started guide <a href="https://backblaze-prod.us.document360.io/docs/cloud-storage-enable-backblaze-b2" translate="no">here</a>.

## Authentication

The B2 Native API uses application keys to authenticate requests. Please refer to our [guide on creating and using application keys](https://backblaze-prod.us.document360.io/docs/cloud-storage-application-keys) for more information.

## API Base URL

The base URL that you will use for most of the B2 Native API operations is returned by the [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) call. The base URL looks similar to `https://apiNNN.backblazeb2.com` with `NNN` being the cluster number containing your account. For information about constructing the API URL, see [Call the B2 Native API.](https://www.backblaze.com/docs/cloud-storage-call-the-native-api)

## Request and Response Formats

The following request and response values are possible using the B2 Native API.

### Status Codes

For all calls to the B2 Native API, the HTTP status code that is returned indicates success or failure. Unsuccessful calls return a JSON error structure in the body of the response that includes the status: a "code" that is a short string and a "message" that is intended only for humans.

A status of 200 (OK) means success, and 206 (Partial Content) means success when downloading using the Range header. Any code in the 400 or 500 range is a failure. At present, the API does not use redirects (status codes in the 300 range).

### Error Structure

Failures to connect to the Backblaze B2 Cloud Storage servers and networking problems in general can cause errors, which are reported in a standard format.

Any code other than 200 is an error and the response contains a JSON error structure indicating what went wrong. The documentation for each API includes information on the specific errors that are returned for that API; the general classes of errors are as follows:

### HTTP Status Codes

The general classes of errors are included in the following table:

<table style="width:100%">
<colgroup>
<col style="width: 50%" />
<col style="width: 50%" />
</colgroup>
<tbody>
<tr>
<td style="text-align: right; width: 13.7185%; vertical-align: top;">200</td>
<td style="width: 86.2036%">The request was successful, and the response contains the JSON structure described in the page for the call.</td>
</tr>
<tr>
<td style="text-align: right; width: 13.7185%; vertical-align: top;">400</td>
<td style="width: 86.2036%"><strong>BAD REQUEST</strong><br />
There is a problem with a passed in request parameters - the JSON error structure returned will contain an error code of <code>bad_request</code> and a human-readable error message describing the problem.</td>
</tr>
<tr>
<td style="text-align: right; width: 13.7185%; vertical-align: top;">401</td>
<td style="width: 86.2036%"><strong>UNAUTHORIZED</strong><br />
&#10;<p>When calling <code>b2_authorize_account</code>, this means that there was something wrong with the applicationKeyId or with the application key that was provided. The code unauthorized means that the application key is bad. The code unsupported means that the application key is only valid in a later version of the API.</p>
<p>When uploading data using <code>b2_upload_file</code> or <code>b2_upload_part</code>, this can mean a variety of things. Try calling <code>b2_get_upload_url</code> or <code>b2_get_upload_part_url</code> again to get a new upload target and auth token. That call will either work or provide a meaningful error code.</p>
<p>For all other API calls, the code returned tells you what to do. The code <code>unauthorized</code> means that the auth token is valid, but does not allow you to make this call with these parameters. When the code is either <code>bad_auth_token</code> or <code>expired_auth_token</code> you should call <code>b2_authorize_account</code> again to get a new auth token.</p></td>
</tr>
<tr>
<td style="text-align: right; width: 13.7185%; vertical-align: top;">403</td>
<td style="width: 86.2036%"><strong>FORBIDDEN</strong><br />
You have a reached a storage cap limit, or account access may be impacted in some other way; see the human-readable message.</td>
</tr>
<tr>
<td style="text-align: right; width: 13.7185%; vertical-align: top;">408</td>
<td style="width: 86.2036%"><strong>REQUEST TIMEOUT</strong><br />
The service timed out trying to read your request.</td>
</tr>
<tr>
<td style="text-align: right; width: 13.7185%; vertical-align: top;">429</td>
<td style="width: 86.2036%"><strong>TOO MANY REQUESTS</strong><br />
B2 may limit API requests on a per-account basis.</td>
</tr>
<tr>
<td style="text-align: right; width: 13.7185%; vertical-align: top;">500</td>
<td style="width: 86.2036%"><strong>INTERNAL ERROR</strong><br />
An unexpected error has occurred.</td>
</tr>
<tr>
<td style="text-align: right; width: 13.7185%; vertical-align: top;">503</td>
<td style="width: 86.2036%"><strong>SERVICE UNAVAILABLE</strong><br />
The service is temporarily unavailable. The human-readable message identifies the nature of the issue, in general we recommend retrying with an exponential backoff between retries in response to this error.</td>
</tr>
</tbody>
</table>

For more detailed information on handling errors, see the <a href="https://backblaze-prod.us.document360.io/docs/cloud-storage-integration-checklist" translate="no">Integration Checklist</a>.

### JSON Error Structure

|  |  |
|---:|----|
| status | The numeric HTTP status code. Always matches the status in the HTTP response. |
| code | A single-identifier code that identifies the error. |
| message | A human-readable message, in English, indicating what went wrong. |

The following example shows a JSON error response:

``` json
{
    "status" : 400,
    "code" : "invalid_bucket_name",
    "message" : "bucket name is too long"
}
```

## API Versions

The current version is `v4`.

Please refer to <a href="https://backblaze-prod.us.document360.io/docs/cloud-storage-native-api-versions" translate="no">API Versions</a> for more detailed information about API version history, including breaking changes and compatibility notes.\
\

<div class="section warningBox">

IPv6 SupportIPv6 is currently only supported for use with the Backblaze S3-compatible API.

</div>

\

\

------------------------------------------------------------------------

Was this article helpful?

Yes

No

Thank you for your feedback! Our team will get back to youHow can we improve this article?Your feedback

Need more information

Difficult to understand

Inaccurate or irrelevant content

Missing/broken link

OthersCommentComment (Optional)

Character limit : 500Please enter your commentEmail (Optional)Email

Notify me about change\
Please enter a valid email

Cancel

------------------------------------------------------------------------

###### What's Next

- [b2_authorize_account](/apidocs/b2-authorize-account)

Table of contents

- 

</div>