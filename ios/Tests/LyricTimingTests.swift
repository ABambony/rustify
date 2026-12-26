import Foundation

func expect(_ cond: @autoclosure () -> Bool, _ message: String) {
    guard cond() else { fatalError(message) }
}
func row(_ words:String, _ start:UInt64, _ end:UInt64?=nil, cues:[LyricsData.Line.Syllable]=[], ruby:[LyricsData.Line.Ruby]=[]) -> LyricsData.Line {
    .init(startMs:start,endMs:end,words:words,roman:"",ruby:ruby,syllables:cues)
}
func line(_ words:String, _ start:UInt64, _ end:UInt64?, cues:[LyricsData.Line.Syllable]=[], timed:Bool=true) -> PreparedLyricLine {
    .init(index:0,source:row(words,start,cues:cues),intervalEnd:end,timed:timed)
}

@main
struct LyricTimingTests {
    static func main() {
        let basic=line("ab cdef gh",1000,3000)
        let timed=basic.segments.filter{$0.startMs != nil}
        expect(basic.estimated && timed.count==3,"line-only estimates 3 words")
        expect(timed[0].startMs==1000 && timed[0].endMs==1540,"Windows first interval")
        expect(timed[1].startMs==1540 && timed[1].endMs==2440,"Windows middle interval")
        expect(timed[2].startMs==2440 && timed[2].endMs==2800,"Windows final interval")
        expect(line("a b",0,60_000).segments.last?.endMs==5400,"5400ms cap")
        expect(timed[0].progress(at:1135,wholeWord:false)==0.25,"quarter progress")
        expect(timed[0].progress(at:1270,wholeWord:false)==0.5,"half progress")
        expect(timed[0].progress(at:1405,wholeWord:false)==0.75,"three-quarter progress")
        expect(timed[0].progress(at:1070,wholeWord:true)==0.5,"140ms word rise")
        let unicode="e\u{301} 👩‍🚀 漢字 مرحبا שָׁלוֹם"
        let u=line(unicode,100,6100)
        expect(u.segments.map(\.text).joined()==unicode,"Unicode exact concatenation")
        expect(u.segments.map{Array($0.text)}.flatMap{$0}==Array(unicode),"Never splits extended grapheme")
        expect(u.segments.contains{$0.text.contains("👩‍🚀")},"ZWJ remains whole")
        expect(u.segments.filter{$0.startMs != nil}.last?.endMs==5500,"Unicode timing cap")
        let exactText="e\u{301} 👩‍🚀 next"
        let nextOffset="e\u{301} 👩‍🚀 ".utf8.count
        let exact=line(exactText,1000,2400,cues:[.init(start:0,startMs:1100,endMs:1500),.init(start:nextOffset,startMs:2000,endMs:2800)])
        expect(!exact.estimated&&exact.hasTiming,"provider cues")
        expect(exact.segments[0].startMs==1100&&exact.segments[0].endMs==1500,"provider cue exact")
        expect(exact.segments[1].endMs==2800,"explicit overlap not truncated by next line")
        expect(exact.segments[0].progress(at:1300,wholeWord:false)==0.5,"actual cue fill")
        let malformed=line(exactText,1000,3000,cues:[.init(start:1,startMs:1100,endMs:1500)])
        expect(malformed.estimated && malformed.segments.map(\.text).joined()==exactText,"invalid intra-grapheme cue uses honest estimate")
        let derivedEnd=line("one two",1000,4000,cues:[.init(start:0,startMs:1100,endMs:nil),.init(start:4,startMs:2000,endMs:2800)])
        expect(derivedEnd.estimated && derivedEnd.hasTiming,"missing end inferred from the next cue is labeled")
        expect(derivedEnd.segments[0].endMs==2000 && derivedEnd.segments[1].endMs==2800,"valid cue timestamps are preserved")
        let guessedEnd=line("one",1000,nil,cues:[.init(start:0,startMs:1100,endMs:nil)])
        expect(guessedEnd.estimated && guessedEnd.hasTiming && guessedEnd.segments[0].endMs==2650,"last cue end guess is labeled even with unknown duration")
        for invalidEnd: UInt64 in [1000,1100] {
            let brokenEnd=line("one",1000,4000,cues:[.init(start:0,startMs:1100,endMs:invalidEnd)])
            expect(brokenEnd.estimated && brokenEnd.segments[0].endMs==2650,"reversed or zero-length cue end is repaired and labeled")
        }
        let clipped=line("one two",1000,4000,cues:[.init(start:0,startMs:1100,endMs:2500),.init(start:4,startMs:2000,endMs:2800)])
        expect(clipped.estimated && clipped.segments[0].endMs==2000,"conflicting explicit end clipped to another cue is labeled")
        let partial=line(exactText,1000,4000,cues:[.init(start:0,startMs:1100,endMs:1500),.init(start:1,startMs:1600,endMs:1800),.init(start:nextOffset,startMs:2000,endMs:2800)])
        expect(partial.estimated && partial.segments.map(\.text).joined()==exactText,"invalid cue mixed with valid cues is not advertised as exact")
        let disabledCues=line("one",1000,4000,cues:[.init(start:0,startMs:1100,endMs:nil)],timed:false)
        expect(!disabledCues.estimated && !disabledCues.hasTiming,"unsynced invalid cue metadata remains untimed")
        let mixedSource=LyricsData(provider:"Synthetic",syncType:"SYLLABLE_SYNCED",lines:[
            row("one",1000,cues:[.init(start:0,startMs:1100,endMs:1500)]),
            row("two",2000,cues:[.init(start:0,startMs:2100,endMs:nil)])
        ],isRTL:false,hasFurigana:false,hasRomanization:false)
        let mixedDocument=PreparedLyricsDocument(mixedSource,duration:4000)
        expect(mixedDocument.hasEstimatedTiming && !mixedDocument.lines[0].estimated && mixedDocument.lines[1].estimated,"document distinguishes exact and estimated lines")
        let missing=line("no end",1000,nil)
        expect(!missing.estimated && !missing.hasTiming,"unknown duration is not fabricated")
        let untimed=line("no cues",0,5000,timed:false)
        expect(!untimed.estimated && !untimed.hasTiming,"unsynced no automatic motion")
        let source=LyricsData(provider:"Synthetic",syncType:"LINE_SYNCED",lines:[row("one",1000,3000),row("two",2000,3300),row("three",5000)],isRTL:false,hasFurigana:false,hasRomanization:false)
        let doc=PreparedLyricsDocument(source,duration:8000)
        expect(doc.contains(0,primary:0)&&doc.contains(1,primary:0),"explicit overlap group")
        expect(doc.cursor(at:2300).line==0&&doc.cursor(at:5100).line==2,"cue grouping cursor")
        expect(lyricPosition(1000,offset:-2000)==0&&lyricPosition(1000,offset:300)==1300,"signed bounded offset")
        print("PASS: Windows duration, precise overlap, progressive fill, estimated label, extended graphemes, RTL, malformed bounds, untimed/unknown, cursor and signed offset")
    }
}
