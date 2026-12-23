import XCTest
@testable import FliksTV

final class RelatedMediaTests: XCTestCase {
    func testCollectionDecodesAndLeavesTheCurrentTitleOut() throws {
        let json = Data("""
        {"id":null,"collectionId":3,"name":"Saga","items":[
          {"id":1,"title":"A","year":2001,"posterUrl":null,"fanartUrl":null,"rating":null,"genres":[],"hasFile":true},
          {"id":2,"title":"B","year":null,"posterUrl":"/p","fanartUrl":"/f","rating":7.5,"genres":["Drama"],"hasFile":false}]}
        """.utf8)
        let collection = try JSONDecoder.fliks.decode(MediaCollection.self, from: json)
        XCTAssertEqual(collection.name, "Saga")
        XCTAssertEqual(collection.others(than: 1).map(\.id), [2])
    }
}
