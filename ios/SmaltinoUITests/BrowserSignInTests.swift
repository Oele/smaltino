import Foundation
import XCTest

final class BrowserSignInTests: XCTestCase {
    private let redirects = ["https://links.smaltino.org/oauth", "net.oele.smaltino:/oauth"]

    func testAQueryCallbackMayEndWithAnEmptyFragment() throws {
        for redirect in redirects {
            for query in ["?code=example&state=state", "?loginToken=example&smaltino_sso=state"] {
                for ending in ["", "#"] {
                    let url = try XCTUnwrap(URL(string: redirect + query + ending))
                    XCTAssertTrue(BrowserSignIn.matches(url, redirect: redirect), url.absoluteString)
                }
            }
        }
    }

    func testTheCallbackMustMatchTheRegisteredAddressAndHaveNoFragmentData() throws {
        for redirect in redirects {
            for suffix in ["#", "/?code=example#", "?code=example#part", "?code=example#%23"] {
                let url = try XCTUnwrap(URL(string: redirect + suffix))
                XCTAssertFalse(BrowserSignIn.matches(url, redirect: redirect), url.absoluteString)
            }
        }
        let privateReturn = try XCTUnwrap(URL(string: "net.oele.smaltino:/oauth?code=example#"))
        XCTAssertFalse(BrowserSignIn.matches(privateReturn, redirect: "https://links.smaltino.org/oauth"))
        let otherHost = try XCTUnwrap(URL(string: "https://smaltino.org/oauth?code=example#"))
        XCTAssertFalse(BrowserSignIn.matches(otherHost, redirect: "https://links.smaltino.org/oauth"))
    }
}
