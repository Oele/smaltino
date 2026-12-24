import Foundation
import XCTest

final class BrowserSignInTests: XCTestCase {
    private let redirects = ["https://links.smaltino.org/oauth", "net.oele.smaltino:/oauth"]

    func testOnlyFreshOAuthWithCreateOffersSignup() {
        XCTAssertFalse(BrowserSignIn.offersSignup(nil, fresh: true))
        for password in [false, true] {
            for sso in [false, true] {
                for browser in [false, true] {
                    for create in [false, true] {
                        let ways = SignInWays(password: password, browser: browser, sso: sso, create: create)
                        XCTAssertEqual(BrowserSignIn.offersSignup(ways, fresh: true), browser && create)
                        XCTAssertFalse(BrowserSignIn.offersSignup(ways, fresh: false))
                    }
                }
            }
        }
    }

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
